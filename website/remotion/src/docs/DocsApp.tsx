import { QueryClientProvider, type QueryClient } from '@tanstack/react-query';
import { useLayoutEffect, type ReactNode } from 'react';
import { AbsoluteFill } from 'remotion';
import { MemoryRouter, Route, Routes, useNavigate } from 'react-router-dom';
import { AppShell } from '../../../../web/src/components/AppShell';
import { ToastProvider } from '../../../../web/src/components/ToastProvider';
import { ConfirmProvider } from '../../../../web/src/components/ui/confirm-dialog';
import { AgentsPage } from '../../../../web/src/features/agents/AgentsPage';
import { SessionContext } from '../../../../web/src/features/auth/useSession';
import { BoardPage } from '../../../../web/src/features/board/BoardPage';
import { BrowserPage } from '../../../../web/src/features/browser/BrowserPage';
import { ChatPage } from '../../../../web/src/features/chat/ChatPage';
import { CodeReviewPage } from '../../../../web/src/features/code/CodeReviewPage';
import type { InlineCommentDraft } from '../../../../web/src/features/code/DiffViewer';
import { KnowledgePage } from '../../../../web/src/features/knowledge/KnowledgePage';
import { PluginsPage } from '../../../../web/src/features/plugins/PluginsPage';
import { ThemeProvider } from '../../../../web/src/features/theme/ThemeProvider';
import { KeyboardProvider } from '../../../../web/src/features/keyboard/KeyboardProvider';
import { FilePreviewProvider } from '../../../../web/src/features/files/FilePreviewProvider';
import logoDark from '../../../../web/public/logo-dark.webp';
import '@fontsource/roboto/400.css';
import '@fontsource/roboto/500.css';
import '@fontsource/roboto/700.css';
import '../hero/tokens.css';
import '../hero/tailwind.css';
import './stage.css';
import { USER_ID } from '../hero/fixtures';
import { SIGN_IN_HOST } from './fixtures';

function PathSync({ path }: { path: string }) {
  const navigate = useNavigate();
  useLayoutEffect(() => {
    navigate(path, { replace: true });
  }, [navigate, path]);
  return null;
}

const session = {
  user: { id: USER_ID, email: '', role: 'admin' as const },
  loading: false,
  desktopMode: true,
  establishSession: () => {},
  logout: async () => {},
};

export function DocsChrome({
  client,
  initialPath,
  children,
  reviewComments,
}: {
  client: QueryClient;
  initialPath: string;
  children?: ReactNode;
  reviewComments?: InlineCommentDraft[];
}) {
  useLayoutEffect(() => {
    document.documentElement.setAttribute('data-theme', 'dark');
    for (const img of document.querySelectorAll('img[alt="Coppice"]')) {
      if (img instanceof HTMLImageElement) {
        img.src = logoDark;
        img.srcset = logoDark;
      }
    }
    const active = document.activeElement;
    if (active instanceof HTMLElement && active !== document.body) active.blur();
  });

  return (
    <AbsoluteFill style={{ background: '#09090b' }}>
      <QueryClientProvider client={client}>
        <ThemeProvider>
          <SessionContext.Provider value={session}>
            <ToastProvider>
              <ConfirmProvider>
                <MemoryRouter initialEntries={[initialPath]}>
                  <PathSync path={initialPath} />
                  <KeyboardProvider>
                    <FilePreviewProvider ticketId={null}>
                      <Routes>
                        <Route element={<AppShell />}>
                          <Route path="/boards/:boardId" element={<BoardPage />} />
                          <Route path="/agents" element={<AgentsPage />} />
                          <Route path="/chat/:sessionId" element={<ChatPage />} />
                          <Route path="/knowledge" element={<KnowledgePage />} />
                          <Route path="/browser" element={<BrowserPage />} />
                          <Route path="/settings/plugins" element={<PluginsPage />} />
                        </Route>
                        <Route
                          path="/code"
                          element={<CodeReviewPage seedInlineComments={reviewComments} />}
                        />
                      </Routes>
                      {children}
                    </FilePreviewProvider>
                  </KeyboardProvider>
                </MemoryRouter>
              </ConfirmProvider>
            </ToastProvider>
          </SessionContext.Provider>
        </ThemeProvider>
      </QueryClientProvider>
    </AbsoluteFill>
  );
}

export function BrowserSignInPreview() {
  useLayoutEffect(() => {
    const host = document.querySelector('[data-testid="browser-content"]');
    if (!(host instanceof HTMLElement)) return;
    if (host.querySelector('.docs-browser-page')) return;
    const page = document.createElement('div');
    page.className = 'docs-browser-page';
    page.innerHTML = `
      <div class="docs-browser-card">
        <h2>Sign in</h2>
        <p>Continue to ${SIGN_IN_HOST}</p>
        <label>Workspace account</label>
        <div class="docs-browser-field"></div>
        <label>Password</label>
        <div class="docs-browser-field"></div>
        <div class="docs-browser-submit">Continue</div>
      </div>
    `;
    host.appendChild(page);
  });
  return null;
}
