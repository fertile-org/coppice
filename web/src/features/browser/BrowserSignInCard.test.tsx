import '@testing-library/jest-dom/vitest';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MemoryRouter, Route, Routes, useSearchParams } from 'react-router-dom';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { BrowserSignInCard } from './BrowserSignInCard';

function BrowserTarget() {
  const [params] = useSearchParams();
  return <div>Opened {params.get('tab') ?? params.get('url')}</div>;
}

function renderCard() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <Routes>
          <Route
            path="/"
            element={
              <BrowserSignInCard
                id="req-1"
                summary="Waiting for you to sign in to substack.com"
                reason="The draft is behind a login."
                tabId="tab-1"
                status="pending"
              />
            }
          />
          <Route path="/browser" element={<BrowserTarget />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

describe('BrowserSignInCard', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    sessionStorage.clear();
    delete window.coppiceDesktop;
  });

  it('opens the browser on the waiting tab', () => {
    renderCard();
    fireEvent.click(screen.getByRole('button', { name: 'Open browser' }));
    expect(screen.getByText('Opened tab-1')).toBeInTheDocument();
    expect(sessionStorage.getItem('coppice.browserSignInTakeover')).toBeNull();
  });

  it('marks the sign-in done', async () => {
    const fetchMock = vi.fn(async () => new Response(null, { status: 204 }));
    vi.stubGlobal('fetch', fetchMock);
    renderCard();
    fireEvent.click(screen.getByRole('button', { name: 'Done' }));
    await waitFor(() => {
      expect(fetchMock).toHaveBeenCalledWith(
        '/api/browser-sign-ins/req-1/done',
        expect.objectContaining({ method: 'POST' }),
      );
    });
  });

  it('shows Expired or Already handled when the card is gone', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () =>
        new Response(JSON.stringify({ state: 'expired' }), {
          status: 404,
          headers: { 'Content-Type': 'application/json' },
        }),
      ),
    );
    renderCard();
    fireEvent.click(screen.getByRole('button', { name: 'Done' }));
    expect(
      await screen.findByText(
        'Sign-in expired. Ask the agent in a comment to request the sign-in again.',
      ),
    ).toBeInTheDocument();
  });

  it('dismisses a failed sign-in card', async () => {
    const fetchMock = vi.fn(async () => new Response(null, { status: 204 }));
    vi.stubGlobal('fetch', fetchMock);
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    render(
      <QueryClientProvider client={client}>
        <MemoryRouter>
          <BrowserSignInCard
            id="req-9"
            summary="This ticket has no repository, so the work cannot continue."
            status="rejected"
          />
        </MemoryRouter>
      </QueryClientProvider>,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Dismiss' }));
    await waitFor(() =>
      expect(fetchMock).toHaveBeenCalledWith(
        '/api/browser-sign-ins/req-9/dismiss',
        expect.objectContaining({ method: 'POST' }),
      ),
    );
    await waitFor(() =>
      expect(screen.queryByTestId('browser-sign-in-closed')).not.toBeInTheDocument(),
    );
  });

  it('opens the address when there is no tab id', () => {
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    render(
      <QueryClientProvider client={client}>
        <MemoryRouter>
          <Routes>
            <Route
              path="/"
              element={
                <BrowserSignInCard
                  id="req-2"
                  summary="Waiting for you to sign in to example.com"
                  url="https://example.com/login"
                  status="pending"
                />
              }
            />
            <Route path="/browser" element={<BrowserTarget />} />
          </Routes>
        </MemoryRouter>
      </QueryClientProvider>,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Open browser' }));
    expect(screen.getByText('Opened https://example.com/login')).toBeInTheDocument();
  });

  it('hands the browser back on Cancel when this card took over', async () => {
    const handBack = vi.fn(async () => ({
      activeTabId: null,
      tabs: [],
      holder: null,
      paused: false,
    }));
    window.coppiceDesktop = {
      pickDirectory: async () => null,
      agentBrowser: { handBack } as unknown as NonNullable<
        Window['coppiceDesktop']
      >['agentBrowser'],
    };
    sessionStorage.setItem('coppice.browserSignInTakeover', 'req-1');
    vi.stubGlobal('fetch', vi.fn(async () => new Response(null, { status: 204 })));
    renderCard();
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(handBack).toHaveBeenCalled());
  });

  it('refreshes the chat session after Done', async () => {
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    const invalidate = vi.spyOn(client, 'invalidateQueries');
    vi.stubGlobal('fetch', vi.fn(async () => new Response(null, { status: 204 })));
    render(
      <QueryClientProvider client={client}>
        <MemoryRouter>
          <BrowserSignInCard
            id="req-3"
            summary="Waiting"
            sessionId="session-9"
            status="pending"
          />
        </MemoryRouter>
      </QueryClientProvider>,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Done' }));
    await waitFor(() =>
      expect(invalidate).toHaveBeenCalledWith({ queryKey: ['chat-sessions'] }),
    );
    expect(invalidate).toHaveBeenCalledWith({
      queryKey: ['chat-sessions', 'detail', 'session-9'],
    });
  });

  it('asks before continuing when the tab is still on the sign-in page', async () => {
    const handBack = vi.fn(async () => ({
      activeTabId: 'tab-1',
      tabs: [],
      holder: null,
      paused: false,
    }));
    const fetchMock = vi.fn(async () => new Response(null, { status: 204 }));
    vi.stubGlobal('fetch', fetchMock);
    window.coppiceDesktop = {
      pickDirectory: async () => null,
      agentBrowser: {
        getState: async () => ({
          activeTabId: 'tab-1',
          tabs: [
            {
              id: 'tab-1',
              title: 'Login',
              url: 'https://example.com/login',
              loading: false,
              error: null,
              canGoBack: false,
              canGoForward: false,
            },
          ],
          holder: null,
          paused: true,
        }),
        handBack,
      } as unknown as NonNullable<Window['coppiceDesktop']>['agentBrowser'],
    };
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    render(
      <QueryClientProvider client={client}>
        <MemoryRouter>
          <BrowserSignInCard
            id="req-4"
            summary="Waiting"
            url="https://example.com/login"
            tabId="tab-1"
            status="pending"
          />
        </MemoryRouter>
      </QueryClientProvider>,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Done' }));
    expect(
      await screen.findByText(
        "It looks like you're still on the sign-in page. Continue anyway?",
      ),
    ).toBeInTheDocument();
    expect(handBack).not.toHaveBeenCalled();
    expect(fetchMock).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Back' }));
    expect(
      screen.queryByText(
        "It looks like you're still on the sign-in page. Continue anyway?",
      ),
    ).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Done' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Continue' }));
    await waitFor(() => expect(handBack).toHaveBeenCalled());
    await waitFor(() =>
      expect(fetchMock).toHaveBeenCalledWith(
        '/api/browser-sign-ins/req-4/done',
        expect.objectContaining({ method: 'POST' }),
      ),
    );
  });

  it('says the stored link was shortened', () => {
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    render(
      <QueryClientProvider client={client}>
        <MemoryRouter>
          <BrowserSignInCard
            id="req-5"
            summary="Waiting"
            url="https://example.com/login/redacted"
            status="pending"
          />
        </MemoryRouter>
      </QueryClientProvider>,
    );
    expect(
      screen.getByText(
        'Coppice removed part of this link for privacy. After you sign in, you may need to find the page again.',
      ),
    ).toBeInTheDocument();
  });
});
