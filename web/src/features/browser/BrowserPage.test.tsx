import '@testing-library/jest-dom/vitest';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MemoryRouter, Route, Routes } from 'react-router-dom';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ToastProvider } from '../../components/ToastProvider';
import type { AgentBrowserBridge, AgentBrowserState } from '../../lib/desktop';
import { BrowserPage } from './BrowserPage';

function emptyState(): AgentBrowserState {
  return { activeTabId: null, tabs: [], holder: null, paused: false };
}

function mockBridge(initial: AgentBrowserState = emptyState()) {
  let state = initial;
  const listeners = new Set<(next: AgentBrowserState) => void>();
  const emit = () => {
    for (const listener of listeners) listener(state);
  };
  const bridge: AgentBrowserBridge = {
    getState: vi.fn(async () => state),
    createTab: vi.fn(async (url = 'about:blank') => {
      const tab = {
        id: 'tab-1',
        title: url === 'about:blank' ? 'New tab' : url,
        url,
        loading: false,
        error: null,
        canGoBack: false,
        canGoForward: false,
      };
      state = { activeTabId: tab.id, tabs: [tab], holder: state.holder, paused: state.paused };
      emit();
      return tab;
    }),
    closeTab: vi.fn(async () => {
      state = emptyState();
      emit();
      return state;
    }),
    selectTab: vi.fn(async () => state.tabs[0] ?? null),
    navigate: vi.fn(async (_id, url) => {
      const tab = {
        id: 'tab-1',
        title: url,
        url,
        loading: false,
        error: null,
        canGoBack: false,
        canGoForward: false,
      };
      state = { activeTabId: tab.id, tabs: [tab], holder: state.holder, paused: state.paused };
      emit();
      return tab;
    }),
    goBack: vi.fn(async () => null),
    goForward: vi.fn(async () => null),
    reload: vi.fn(async () => state.tabs[0] ?? null),
    setBounds: vi.fn(async (bounds) => bounds),
    show: vi.fn(async () => undefined),
    hide: vi.fn(async () => undefined),
    clearData: vi.fn(async () => ({ cleared: true, origin: null })),
    takeOver: vi.fn(async () => {
      state = {
        ...state,
        paused: true,
        holder: state.holder ?? {
          agentName: 'Researcher',
          contextLabel: 'ticket "Weekly X digest"',
          mode: 'read only',
        },
      };
      emit();
      return state;
    }),
    handBack: vi.fn(async () => {
      state = { ...state, paused: false };
      emit();
      return state;
    }),
    onState: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
  return { bridge, getState: () => state, setState: (next: AgentBrowserState) => {
    state = next;
    emit();
  } };
}

function renderBrowser(path = '/browser') {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={client}>
      <ToastProvider>
        <MemoryRouter initialEntries={[path]}>
          <Routes>
            <Route path="/browser" element={<BrowserPage />} />
            <Route path="/boards" element={<div>Boards home</div>} />
          </Routes>
        </MemoryRouter>
      </ToastProvider>
    </QueryClientProvider>,
  );
}

describe('BrowserPage', () => {
  afterEach(() => {
    delete window.coppiceDesktop;
    sessionStorage.clear();
  });

  it('redirects away when the desktop bridge is missing', async () => {
    renderBrowser();
    expect(await screen.findByText('Boards home')).toBeInTheDocument();
    expect(screen.queryByTestId('browser-page')).not.toBeInTheDocument();
  });

  it('shows the empty state from design option A', async () => {
    const { bridge } = mockBridge();
    window.coppiceDesktop = {
      pickDirectory: async () => null,
      agentBrowser: bridge,
    };
    renderBrowser();

    expect(await screen.findByTestId('browser-empty')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'About this browser' }));
    expect(screen.getByRole('dialog', { name: 'About this browser' })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Read more' })).toHaveAttribute(
      'href',
      'https://getcoppice.app/docs/signed-in-sites',
    );
    expect(
      screen.getByText('Sign in once, and agents can read these sites.'),
    ).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Open x.com' })).not.toBeInTheDocument();
    expect(screen.getByText(/Type an address above and sign in/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Back' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Forward' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Reload' })).toBeDisabled();
    await waitFor(() => expect(bridge.show).toHaveBeenCalled());
  });

  it('opens Manage logins filled from the active tab origin', async () => {
    const { bridge } = mockBridge({
      activeTabId: 'tab-1',
      tabs: [
        {
          id: 'tab-1',
          title: 'x.com',
          url: 'https://x.com/home',
          loading: false,
          error: null,
          canGoBack: false,
          canGoForward: false,
        },
      ],
      holder: null,
      paused: false,
    });
    window.coppiceDesktop = {
      pickDirectory: async () => null,
      agentBrowser: bridge,
    };
    renderBrowser();

    fireEvent.click(await screen.findByRole('button', { name: 'Manage logins' }));
    expect(screen.getByTestId('agent-browser-clear')).toBeInTheDocument();
    expect(screen.getByLabelText('Site URL or origin')).toHaveValue('https://x.com');
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    expect(screen.queryByTestId('agent-browser-clear')).not.toBeInTheDocument();
  });

  it('opens a site from the empty state and shows a load error', async () => {
    const { bridge, setState } = mockBridge();
    window.coppiceDesktop = {
      pickDirectory: async () => null,
      agentBrowser: bridge,
    };
    renderBrowser();
    await screen.findByTestId('browser-empty');

    fireEvent.change(screen.getByRole('textbox', { name: 'Address' }), {
      target: { value: 'https://github.com' },
    });
    fireEvent.submit(screen.getByRole('textbox', { name: 'Address' }).closest('form')!);
    await waitFor(() => expect(bridge.createTab).toHaveBeenCalledWith('https://github.com'));

    setState({
      activeTabId: 'tab-1',
      tabs: [
        {
          id: 'tab-1',
          title: 'substack.com',
          url: 'https://substack.com/inbox',
          loading: false,
          error: 'ERR_NAME_NOT_RESOLVED',
          canGoBack: true,
          canGoForward: false,
        },
      ],
      holder: null,
      paused: false,
    });

    const error = await screen.findByTestId('browser-error');
    expect(error).toBeInTheDocument();
    expect(screen.getByText(/This page didn't load/)).toBeInTheDocument();
    expect(screen.getByText(/ERR_NAME_NOT_RESOLVED/)).toBeInTheDocument();
    expect(screen.getByText(/Clear logins with Manage logins/)).toBeInTheDocument();
    fireEvent.click(screen.getByTestId('browser-error-reload'));
    expect(bridge.reload).toHaveBeenCalledWith('tab-1');
  });

  it('hides the overlay when leaving the page', async () => {
    const { bridge } = mockBridge();
    window.coppiceDesktop = {
      pickDirectory: async () => null,
      agentBrowser: bridge,
    };
    const { unmount } = renderBrowser();
    await screen.findByTestId('browser-empty');
    unmount();
    expect(bridge.hide).toHaveBeenCalled();
  });

  it('shows the agent banner while holder is set and hides when cleared', async () => {
    const { bridge, setState } = mockBridge({
      activeTabId: 'tab-1',
      tabs: [
        {
          id: 'tab-1',
          title: 'x.com',
          url: 'https://x.com/home',
          loading: false,
          error: null,
          canGoBack: false,
          canGoForward: false,
        },
      ],
      holder: {
        agentName: 'Researcher',
        contextLabel: 'ticket "Weekly X digest"',
        mode: 'read only',
      },
      paused: false,
    });
    window.coppiceDesktop = {
      pickDirectory: async () => null,
      agentBrowser: bridge,
    };
    renderBrowser();

    const banner = await screen.findByTestId('agent-browser-banner');
    expect(banner).toHaveTextContent(/Researcher.*using this browser/);
    expect(banner).toHaveTextContent(/ticket "Weekly X digest"/);
    expect(banner).toHaveTextContent(/read only/);
    expect(screen.getByRole('button', { name: 'Take over' })).toBeInTheDocument();

    setState({
      activeTabId: 'tab-1',
      tabs: [
        {
          id: 'tab-1',
          title: 'x.com',
          url: 'https://x.com/home',
          loading: false,
          error: null,
          canGoBack: false,
          canGoForward: false,
        },
      ],
      holder: null,
      paused: false,
    });

    await waitFor(() => {
      expect(screen.queryByTestId('agent-browser-banner')).not.toBeInTheDocument();
    });
  });

  it('wires Take over and Hand back through the desktop bridge', async () => {
    const { bridge, setState } = mockBridge({
      activeTabId: 'tab-1',
      tabs: [
        {
          id: 'tab-1',
          title: 'x.com',
          url: 'https://x.com/home',
          loading: false,
          error: null,
          canGoBack: false,
          canGoForward: false,
        },
      ],
      holder: {
        agentName: 'Researcher',
        contextLabel: 'ticket "Weekly X digest"',
        mode: 'read only',
      },
      paused: false,
    });
    window.coppiceDesktop = {
      pickDirectory: async () => null,
      agentBrowser: bridge,
    };
    renderBrowser();

    fireEvent.click(await screen.findByRole('button', { name: 'Take over' }));
    await waitFor(() => expect(bridge.takeOver).toHaveBeenCalled());
    expect(await screen.findByRole('button', { name: 'Hand back' })).toBeInTheDocument();
    expect(screen.getByTestId('agent-browser-banner')).toHaveTextContent(/paused while you use/);

    fireEvent.click(screen.getByRole('button', { name: 'Hand back' }));
    await waitFor(() => expect(bridge.handBack).toHaveBeenCalled());

    setState({
      activeTabId: 'tab-1',
      tabs: [
        {
          id: 'tab-1',
          title: 'x.com',
          url: 'https://x.com/home',
          loading: false,
          error: null,
          canGoBack: false,
          canGoForward: false,
        },
      ],
      holder: {
        agentName: 'Researcher',
        contextLabel: 'ticket "Weekly X digest"',
        mode: 'read only',
      },
      paused: false,
    });
    expect(await screen.findByRole('button', { name: 'Take over' })).toBeInTheDocument();
  });

  it('opens the sign-in address when the waiting tab is gone', async () => {
    const { bridge } = mockBridge();
    bridge.selectTab = vi.fn(async () => null);
    window.coppiceDesktop = {
      pickDirectory: async () => null,
      agentBrowser: bridge,
    };
    renderBrowser('/browser?tab=missing&url=https%3A%2F%2Fexample.com%2Flogin');
    await waitFor(() =>
      expect(bridge.createTab).toHaveBeenCalledWith('https://example.com/login'),
    );
    await waitFor(() => expect(bridge.takeOver).toHaveBeenCalled());
  });

  it('opens the site origin when the stored path was redacted', async () => {
    const { bridge } = mockBridge();
    bridge.selectTab = vi.fn(async () => null);
    window.coppiceDesktop = {
      pickDirectory: async () => null,
      agentBrowser: bridge,
    };
    renderBrowser(
      '/browser?tab=missing&url=https%3A%2F%2Fexample.com%2Flogin%2Fredacted',
    );
    await waitFor(() =>
      expect(bridge.createTab).toHaveBeenCalledWith('https://example.com/'),
    );
  });

  it('navigates a tab that is on a different host', async () => {
    const { bridge } = mockBridge({
      activeTabId: 'tab-1',
      tabs: [
        {
          id: 'tab-1',
          title: 'Other',
          url: 'https://other.test/home',
          loading: false,
          error: null,
          canGoBack: false,
          canGoForward: false,
        },
      ],
      holder: null,
      paused: false,
    });
    window.coppiceDesktop = {
      pickDirectory: async () => null,
      agentBrowser: bridge,
    };
    renderBrowser('/browser?tab=tab-1&url=https%3A%2F%2Fexample.com%2Flogin');
    await waitFor(() =>
      expect(bridge.navigate).toHaveBeenCalledWith('tab-1', 'https://example.com/login'),
    );
  });

  it('stays quiet when handing back with nothing waiting', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () =>
        new Response(JSON.stringify({ matched: 0, pending: 0 }), {
          status: 200,
          headers: { 'Content-Type': 'application/json' },
        }),
      ),
    );
    const { bridge } = mockBridge({
      activeTabId: 'tab-1',
      tabs: [
        {
          id: 'tab-1',
          title: 'Example',
          url: 'https://example.com/home',
          loading: false,
          error: null,
          canGoBack: false,
          canGoForward: false,
        },
      ],
      holder: {
        agentName: 'Researcher',
        contextLabel: 'chat',
        mode: 'read only',
      },
      paused: true,
    });
    window.coppiceDesktop = {
      pickDirectory: async () => null,
      agentBrowser: bridge,
    };
    renderBrowser();
    fireEvent.click(await screen.findByRole('button', { name: 'Hand back' }));
    await waitFor(() => expect(bridge.handBack).toHaveBeenCalled());
    expect(screen.queryByText('No sign-in was waiting for this site. If you signed in, use Done on the sign-in card.')).not.toBeInTheDocument();
  });

  it('says when a sign-in is still waiting for a different site', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () =>
        new Response(JSON.stringify({ matched: 0, pending: 1 }), {
          status: 200,
          headers: { 'Content-Type': 'application/json' },
        }),
      ),
    );
    const { bridge } = mockBridge({
      activeTabId: 'tab-1',
      tabs: [
        {
          id: 'tab-1',
          title: 'Example',
          url: 'https://example.com/home',
          loading: false,
          error: null,
          canGoBack: false,
          canGoForward: false,
        },
      ],
      holder: {
        agentName: 'Researcher',
        contextLabel: 'chat',
        mode: 'read only',
      },
      paused: true,
    });
    window.coppiceDesktop = {
      pickDirectory: async () => null,
      agentBrowser: bridge,
    };
    renderBrowser();
    fireEvent.click(await screen.findByRole('button', { name: 'Hand back' }));
    expect(await screen.findByText('No sign-in was waiting for this site. If you signed in, use Done on the sign-in card.')).toBeInTheDocument();
  });

  it('records the take over only after the browser opens', async () => {
    const { bridge } = mockBridge();
    bridge.selectTab = vi.fn(async () => null);
    window.coppiceDesktop = {
      pickDirectory: async () => null,
      agentBrowser: bridge,
    };
    renderBrowser(
      '/browser?tab=missing&url=https%3A%2F%2Fexample.com%2Flogin&signIn=req-9',
    );
    await waitFor(() => expect(bridge.takeOver).toHaveBeenCalled());
    expect(sessionStorage.getItem('coppice.browserSignInTakeover')).toBe('req-9');
  });

  it('does not claim a take over that was already in progress', async () => {
    const { bridge } = mockBridge({
      activeTabId: 'tab-1',
      tabs: [
        {
          id: 'tab-1',
          title: 'Example',
          url: 'https://example.com/login',
          loading: false,
          error: null,
          canGoBack: false,
          canGoForward: false,
        },
      ],
      holder: {
        agentName: 'Researcher',
        contextLabel: 'chat',
        mode: 'read only',
      },
      paused: true,
    });
    window.coppiceDesktop = {
      pickDirectory: async () => null,
      agentBrowser: bridge,
    };
    renderBrowser('/browser?tab=tab-1&signIn=req-9');
    await waitFor(() => expect(bridge.takeOver).toHaveBeenCalled());
    expect(sessionStorage.getItem('coppice.browserSignInTakeover')).toBeNull();
  });
});
