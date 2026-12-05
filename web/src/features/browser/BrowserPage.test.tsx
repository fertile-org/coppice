import '@testing-library/jest-dom/vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MemoryRouter, Route, Routes } from 'react-router-dom';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { AgentBrowserBridge, AgentBrowserState } from '../../lib/desktop';
import { BrowserPage } from './BrowserPage';

function emptyState(): AgentBrowserState {
  return { activeTabId: null, tabs: [] };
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
      state = { activeTabId: tab.id, tabs: [tab] };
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
      state = { activeTabId: tab.id, tabs: [tab] };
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

function renderBrowser() {
  return render(
    <MemoryRouter initialEntries={['/browser']}>
      <Routes>
        <Route path="/browser" element={<BrowserPage />} />
        <Route path="/boards" element={<div>Boards home</div>} />
      </Routes>
    </MemoryRouter>,
  );
}

describe('BrowserPage', () => {
  afterEach(() => {
    delete window.coppiceDesktop;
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
    expect(
      screen.getByText('Sign in once, and agents can read these sites.'),
    ).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Open x.com' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Back' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Forward' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Reload' })).toBeDisabled();
    await waitFor(() => expect(bridge.show).toHaveBeenCalled());
  });

  it('opens a site from the empty state and shows a load error', async () => {
    const { bridge, setState } = mockBridge();
    window.coppiceDesktop = {
      pickDirectory: async () => null,
      agentBrowser: bridge,
    };
    renderBrowser();
    await screen.findByTestId('browser-empty');

    fireEvent.click(screen.getByRole('button', { name: 'Open x.com' }));
    await waitFor(() => expect(bridge.createTab).toHaveBeenCalledWith('https://x.com'));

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
    });

    const error = await screen.findByTestId('browser-error');
    expect(error).toBeInTheDocument();
    expect(screen.getByText(/This page didn't load/)).toBeInTheDocument();
    expect(screen.getByText(/ERR_NAME_NOT_RESOLVED/)).toBeInTheDocument();
    expect(screen.getByText(/Clear logins in Settings → Browser/)).toBeInTheDocument();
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
});
