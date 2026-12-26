import { QueryClientProvider } from '@tanstack/react-query';
import { useLayoutEffect, useMemo } from 'react';
import { AbsoluteFill, useCurrentFrame } from 'remotion';
import { MemoryRouter, Route, Routes } from 'react-router-dom';
import { AppShell } from '../../../../web/src/components/AppShell';
import { ToastProvider } from '../../../../web/src/components/ToastProvider';
import { ConfirmProvider } from '../../../../web/src/components/ui/confirm-dialog';
import { SessionContext } from '../../../../web/src/features/auth/useSession';
import { BOARD_COLUMNS } from '../../../../web/src/features/board/columns';
import { CodeReviewPage } from '../../../../web/src/features/code/CodeReviewPage';
import type { InlineCommentDraft } from '../../../../web/src/features/code/DiffViewer';
import { DesignDialog } from '../../../../web/src/features/designs/DesignDialog';
import { FilePreviewProvider } from '../../../../web/src/features/files/FilePreviewProvider';
import { KeyboardProvider } from '../../../../web/src/features/keyboard/KeyboardProvider';
import { ThemeProvider } from '../../../../web/src/features/theme/ThemeProvider';
import { AcceptTicketDialog } from '../../../../web/src/features/tickets/AcceptTicketDialog';
import { TicketDrawer } from '../../../../web/src/features/tickets/TicketDrawer';
import { ticketQueryKey } from '../../../../web/src/features/tickets/useTicket';
import logoDark from '../../../../web/public/logo-dark.webp';
import '@fontsource/roboto/400.css';
import '@fontsource/roboto/500.css';
import '@fontsource/roboto/700.css';
import '../hero/tokens.css';
import '../hero/tailwind.css';
import '../hero/stage.css';
import './stage.css';
import { createHeroClient, installHeroEnvironment } from '../hero/environment';
import { HeroBoard } from '../hero/HeroBoard';
import {
  BOARD_ID,
  COMMENT_CHANGE_KEY,
  FILE_PATH,
  REPO_ID,
  STORY_ID,
  USER_ID,
  WORKTREE,
  assigneeForColumn,
  designSet,
  storyTicket,
  supportingTickets,
} from '../hero/fixtures';
import { appearanceColumn, type Move } from '../hero/timeline';
import { DocsChrome } from './DocsApp';
import { DocsVeil } from './DocsVeil';
import { createDocsClient, installDocsEnvironment, setDocsRuntime } from './environment';
import { planReviewTicket, reviewTicket } from './fixtures';
import { boardSceneAt, diffSceneAt, planSceneAt } from './timeline';
import { useDocsReady } from './wait';

installHeroEnvironment();

function scrollingAncestor(node: HTMLElement): HTMLElement | null {
  let current = node.parentElement;
  while (current) {
    const scrolls = /(auto|scroll)/.test(getComputedStyle(current).overflowY);
    if (scrolls && current.scrollHeight > current.clientHeight + 8) return current;
    current = current.parentElement;
  }
  return null;
}

function scrollOffset(scroller: HTMLElement, focus: HTMLElement, padding: number): number {
  return scroller.scrollTop + focus.getBoundingClientRect().top - scroller.getBoundingClientRect().top - padding;
}

function setDrawerScroll(focus: HTMLElement, place: 'start' | 'end') {
  const scroller = scrollingAncestor(focus);
  if (!scroller) {
    focus.scrollIntoView({ block: place === 'start' ? 'start' : 'nearest' });
    return;
  }
  const max = Math.max(0, scroller.scrollHeight - scroller.clientHeight);
  const padding =
    place === 'start' ? 20 : Math.max(24, scroller.clientHeight - focus.getBoundingClientRect().height - 28);
  scroller.scrollTop = Math.min(max, Math.max(0, scrollOffset(scroller, focus, padding)));
}

const session = {
  user: { id: USER_ID, email: '', role: 'admin' },
  loading: false,
  desktopMode: true,
  establishSession: () => {},
  logout: async () => {},
};

function moveFor(column: number): Move {
  const fromCol = Math.floor(column);
  const toCol = Math.min(7, Math.ceil(column));
  const t = fromCol === toCol ? 1 : column - fromCol;
  return { fromCol, toCol: fromCol === toCol ? fromCol : toCol, t };
}

export function BoardWorkflowVideo() {
  const frame = useCurrentFrame();
  const scene = boardSceneAt(frame);
  const client = useMemo(() => createHeroClient(), []);
  const move = moveFor(scene.column);
  const shown = appearanceColumn(move);
  const status = BOARD_COLUMNS[shown]!.status;
  const story = storyTicket(status, assigneeForColumn(shown), scene.live);
  const pads = Array.from({ length: 8 }, () => 0);
  if (move.fromCol === move.toCol) pads[move.toCol] = 1;
  else {
    pads[move.fromCol] = Math.min(1, (1 - move.t) / 0.35);
    pads[move.toCol] = Math.min(1, move.t / 0.35);
  }

  useLayoutEffect(() => {
    document.documentElement.setAttribute('data-theme', 'dark');
    for (const img of document.querySelectorAll('img[alt="Coppice"]')) {
      if (img instanceof HTMLImageElement) {
        img.src = logoDark;
        img.srcset = logoDark;
      }
    }
  });

  useDocsReady('board-workflow', () => document.body.innerText.includes('awesome-app'));

  return (
    <>
      <AbsoluteFill style={{ background: '#09090b' }}>
        <QueryClientProvider client={client}>
          <ThemeProvider>
            <SessionContext.Provider value={session}>
              <ToastProvider>
                <ConfirmProvider>
                  <MemoryRouter initialEntries={[`/boards/${BOARD_ID}`]}>
                    <Routes>
                      <Route element={<AppShell />}>
                        <Route
                          path="/boards/:boardId"
                          element={
                            <HeroBoard
                              scene={{
                                move,
                                column: scene.column,
                                camera: scene.camera,
                                pads,
                                drawer: 0,
                                showDrawer: false,
                                design: 0,
                                showDesign: false,
                                approve: 0,
                                drawerScroll: 0,
                                review: 0,
                                accept: 0,
                                showAccept: false,
                                comment: 0,
                                live: scene.live,
                                caption: {
                                  words: '',
                                  wordOpacity: 0,
                                  fromText: '',
                                  toText: '',
                                  widthMix: 0,
                                  pillOpacity: 0,
                                },
                              }}
                              story={story}
                              others={supportingTickets}
                            />
                          }
                        />
                      </Route>
                    </Routes>
                  </MemoryRouter>
                </ConfirmProvider>
              </ToastProvider>
            </SessionContext.Provider>
          </ThemeProvider>
        </QueryClientProvider>
      </AbsoluteFill>
      <DocsVeil opacity={scene.veil} />
    </>
  );
}

export function PlanAndDesignVideo() {
  const frame = useCurrentFrame();
  const scene = planSceneAt(frame);
  const client = useMemo(() => {
    installDocsEnvironment('plan', true);
    return createDocsClient('plan', true);
  }, []);
  useDocsReady('plan-and-design', () => {
    if (!document.body.innerText.includes('Add a dark mode toggle to Settings')) return false;
    const iframe = document.querySelector('iframe');
    return iframe instanceof HTMLIFrameElement && Boolean(iframe.src);
  });

  useLayoutEffect(() => {
    installDocsEnvironment('plan', scene.questions);
    setDocsRuntime({ kind: 'plan', waitingQuestions: scene.questions });
    client.setQueryData(ticketQueryKey(STORY_ID), planReviewTicket(scene.questions));
    const tickets = client.getQueryData(['tickets', BOARD_ID, false]);
    if (Array.isArray(tickets)) {
      client.setQueryData(
        ['tickets', BOARD_ID, false],
        tickets.map((ticket) =>
          ticket && typeof ticket === 'object' && 'id' in ticket && ticket.id === STORY_ID
            ? planReviewTicket(scene.questions)
            : ticket,
        ),
      );
    }
    const root = document.documentElement;
    root.classList.add('docs-plan-video');
    root.style.setProperty('--docs-drawer-x', `${(1 - scene.drawer) * 100}%`);
    root.style.setProperty('--hero-drawer-x', `${(1 - scene.drawer) * 100}%`);
    const dialog = scene.showDesign ? Math.max(scene.design, 0.02) : 0;
    root.style.setProperty('--docs-dialog', String(dialog));
    root.style.setProperty('--hero-dialog', String(dialog));
    root.style.setProperty('--docs-overlay', String(dialog));
    const approve = [...document.querySelectorAll('button')].find((button) =>
      (button.textContent ?? '').trim().startsWith('Approve'),
    );
    if (approve instanceof HTMLElement) {
      approve.classList.toggle('docs-approve-glow', scene.approve > 0.85);
    }
    // Each Remotion worker keeps its own page. Scroll must come from this
    // frame, or concurrent workers keep different leftover drawer positions.
    if (scene.drawer > 0.5) {
      if (scene.questions) {
        const questions =
          document.querySelector('[data-testid="questions-form"]') ??
          [...document.querySelectorAll('h2, h3, p, span')].find((node) =>
            (node.textContent ?? '').includes('Questions before the plan'),
          );
        if (questions instanceof HTMLElement) setDrawerScroll(questions, 'start');
      } else if (approve instanceof HTMLElement) {
        setDrawerScroll(approve, 'end');
      }
    }
  });

  return (
    <>
      <DocsChrome
        client={client}
        initialPath={`/boards/${BOARD_ID}${scene.showDrawer ? `?ticket=${STORY_ID}` : ''}`}
      >
        <DesignDialog design={designSet} scope={STORY_ID} onClose={() => {}} />
      </DocsChrome>
      <DocsVeil opacity={scene.veil} />
    </>
  );
}

export function DiffAndAcceptVideo() {
  const frame = useCurrentFrame();
  const scene = diffSceneAt(frame);
  const client = useMemo(() => {
    installDocsEnvironment('review');
    return createDocsClient('review');
  }, []);
  const typed = 'Use the existing theme hook.'.slice(
    0,
    Math.max(0, Math.ceil(scene.comment * 'Use the existing theme hook.'.length)),
  );
  const comments: InlineCommentDraft[] | undefined =
    scene.comment > 0
      ? [
          {
            changeKey: COMMENT_CHANGE_KEY,
            path: FILE_PATH,
            line: 4,
            side: 'new',
            body: typed || 'U',
          },
        ]
      : undefined;

  useDocsReady(
    'diff-and-accept',
    () =>
      document.body.innerText.includes('ThemeToggle') ||
      document.body.innerText.includes('Accept') ||
      document.body.innerText.includes('Merge'),
  );

  useLayoutEffect(() => {
    installDocsEnvironment('review');
    client.setQueryData(ticketQueryKey(STORY_ID), reviewTicket());
    document.documentElement.setAttribute('data-theme', 'dark');
    const dialog = scene.showAccept ? Math.max(scene.accept, 0.02) : 0;
    document.documentElement.style.setProperty('--docs-dialog', String(dialog));
    document.documentElement.style.setProperty('--hero-dialog', String(dialog));
    document.documentElement.style.setProperty('--docs-overlay', String(dialog));
    document.documentElement.style.setProperty('--docs-drawer-x', '0%');
    document.documentElement.style.setProperty('--hero-drawer-x', '0%');
    for (const img of document.querySelectorAll('img[alt="Coppice"]')) {
      if (img instanceof HTMLImageElement) {
        img.src = logoDark;
        img.srcset = logoDark;
      }
    }
  });

  return (
    <AbsoluteFill style={{ background: '#09090b' }}>
      <QueryClientProvider client={client}>
        <ThemeProvider>
          <SessionContext.Provider value={session}>
            <ToastProvider>
              <ConfirmProvider>
                <MemoryRouter
                  initialEntries={[
                    `/code?repoId=${REPO_ID}&ticketId=${STORY_ID}&worktree=${encodeURIComponent(WORKTREE)}&baseBranch=main`,
                  ]}
                >
                  <KeyboardProvider>
                    <FilePreviewProvider ticketId={STORY_ID}>
                      <div style={{ opacity: scene.review, height: '100%' }}>
                        <CodeReviewPage seedInlineComments={comments} />
                      </div>
                      {scene.drawer > 0 && (
                        <div style={{ position: 'absolute', inset: 0, opacity: scene.drawer }}>
                          <Routes>
                            <Route element={<AppShell />}>
                              <Route
                                path="/code"
                                element={<TicketDrawer open ticketId={STORY_ID} onClose={() => {}} />}
                              />
                            </Route>
                          </Routes>
                        </div>
                      )}
                      <AcceptTicketDialog ticketId={STORY_ID} open onClose={() => {}} />
                    </FilePreviewProvider>
                  </KeyboardProvider>
                </MemoryRouter>
              </ConfirmProvider>
            </ToastProvider>
          </SessionContext.Provider>
        </ThemeProvider>
      </QueryClientProvider>
      <DocsVeil opacity={scene.veil} />
    </AbsoluteFill>
  );
}
