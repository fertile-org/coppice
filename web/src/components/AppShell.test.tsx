import '@testing-library/jest-dom/vitest';
import { cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { ThemeProvider } from '../features/theme/ThemeProvider';
import { AppShell } from './AppShell';

const sessionState = {
  user: {
    id: '00000000-0000-0000-0000-000000000001',
    email: 'admin@localhost',
    role: 'admin',
  },
  desktopMode: false,
  logout: vi.fn(),
};

vi.mock('../features/auth/useSession', () => ({
  useSession: () => sessionState,
}));

vi.mock('../features/notifications/NotificationBell', () => ({
  NotificationBell: () => <button type="button">Notifications</button>,
}));

vi.mock('../features/tickets/useOpenTicket', () => ({
  useOpenTicket: () => vi.fn(),
}));

function renderShell(initialEntries: string[] = ['/']) {
  return render(
    <ThemeProvider>
      <MemoryRouter initialEntries={initialEntries}>
        <AppShell />
      </MemoryRouter>
    </ThemeProvider>,
  );
}

describe('AppShell', () => {
  beforeEach(() => {
    localStorage.clear();
    sessionState.desktopMode = false;
    sessionState.user = { ...sessionState.user, role: 'admin' };
    document.documentElement.removeAttribute('data-theme');
  });

  it('lists work-zone links as Boards, Chat, Agents, Knowledge, Repositories, Plugins', () => {
    renderShell(['/boards']);

    const work = screen.getByTestId('nav-zone-work');
    expect(
      within(work)
        .getAllByRole('link')
        .map((link) => link.textContent?.trim()),
    ).toEqual(['Boards', 'Chat', 'Agents', 'Knowledge', 'Repositories', 'Plugins']);

    const footer = screen.getByTestId('nav-zone-footer');
    expect(within(footer).getByRole('button', { name: 'System' })).toBeInTheDocument();
    expect(within(footer).getByRole('button', { name: 'Help' })).toBeInTheDocument();
    expect(within(work).queryByRole('button', { name: 'System' })).not.toBeInTheDocument();
  });

  it('puts Skip to board first on a board route', () => {
    renderShell(['/boards/board-1']);

    const skip = screen.getByRole('link', { name: 'Skip to board' });
    const sidebar = screen.getByTestId('app-shell-sidebar');
    expect(
      skip.compareDocumentPosition(sidebar) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    expect(skip).toHaveAttribute('href', '#board');
  });

  it('does not show Skip to board away from a board', () => {
    renderShell(['/boards']);
    expect(screen.queryByRole('link', { name: 'Skip to board' })).not.toBeInTheDocument();
  });

  it('uses chat and default main layouts by route', () => {
    renderShell(['/chat']);
    let main = screen.getByTestId('app-shell-main');
    expect(main).toHaveAttribute('data-layout', 'chat');
    expect(main).toHaveClass('overflow-hidden', 'px-4', 'py-3');
    expect(main).not.toHaveClass('sm:py-5');
    cleanup();

    renderShell(['/boards/00000000-0000-4000-8000-000000000001/runs']);
    main = screen.getByTestId('app-shell-main');
    expect(main).toHaveAttribute('data-layout', 'default');
    expect(main).toHaveClass('overflow-y-auto');
  });

  it('uses board main layout on a board route', () => {
    renderShell(['/boards/00000000-0000-4000-8000-000000000001']);

    const main = screen.getByTestId('app-shell-main');
    expect(main).toHaveAttribute('data-layout', 'board');
    expect(main).toHaveClass('overflow-y-auto');
  });

  it('collapses the sidebar when the toggle is used', () => {
    renderShell();

    fireEvent.click(screen.getByRole('button', { name: 'Collapse sidebar' }));

    const sidebar = screen.getByTestId('app-shell-sidebar');
    expect(sidebar).toHaveAttribute('data-collapsed', 'true');
    expect(
      screen.getByRole('button', { name: 'Expand sidebar' }),
    ).toBeInTheDocument();
  });

  it('shows Chat as the top-bar title only on chat routes', () => {
    renderShell(['/chat']);
    const chatBar = screen.getByTestId('app-shell-topbar');
    expect(within(chatBar).getByRole('heading', { level: 1, name: 'Chat' })).toBeInTheDocument();
    expect(within(chatBar).getByText('admin@localhost')).toBeInTheDocument();
    cleanup();

    renderShell(['/chat/00000000-0000-4000-8000-000000000001']);
    expect(
      within(screen.getByTestId('app-shell-topbar')).getByRole('heading', { level: 1, name: 'Chat' }),
    ).toBeInTheDocument();
    cleanup();

    renderShell(['/boards']);
    const boardsBar = screen.getByTestId('app-shell-topbar');
    expect(within(boardsBar).queryByRole('heading', { level: 1, name: 'Chat' })).not.toBeInTheDocument();
    expect(within(boardsBar).getByText('admin@localhost')).toBeInTheDocument();
  });

  it('keeps the chat title and hides the email in desktop mode', () => {
    sessionState.desktopMode = true;
    renderShell(['/chat']);

    const bar = screen.getByTestId('app-shell-topbar');
    expect(within(bar).getByRole('heading', { level: 1, name: 'Chat' })).toBeInTheDocument();
    expect(screen.queryByText('admin@localhost')).not.toBeInTheDocument();
  });

  it('hides account chrome and Users nav in desktop mode', () => {
    sessionState.desktopMode = true;

    renderShell(['/boards']);

    expect(screen.queryByText('admin@localhost')).not.toBeInTheDocument();
    expect(
      screen.queryByRole('button', { name: 'Sign out' }),
    ).not.toBeInTheDocument();
    expect(
      screen.getByRole('button', { name: 'Notifications' }),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'System' }));
    expect(
      screen.queryByRole('link', { name: 'Users' }),
    ).not.toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Settings' })).toHaveAttribute(
      'href',
      '/settings',
    );
    expect(screen.getByTestId('theme-toggle')).toBeInTheDocument();
  });

  it('lists Settings, Usage, Users, Connectors, Backup, and Logs under System in web mode', () => {
    renderShell(['/boards']);

    const toggle = screen.getByRole('button', { name: 'System' });
    expect(toggle).toHaveAttribute('aria-expanded', 'false');
    expect(screen.queryByRole('link', { name: 'Logs' })).not.toBeInTheDocument();

    fireEvent.click(toggle);
    expect(toggle).toHaveAttribute('aria-expanded', 'true');
    const system = screen.getByTestId('nav-group-system');
    expect(
      within(system)
        .getAllByRole('link')
        .map((link) => [link.textContent?.trim(), link.getAttribute('href')]),
    ).toEqual([
      ['Settings', '/settings'],
      ['Usage', '/settings/usage'],
      ['Users', '/settings/users'],
      ['Connectors', '/system/connectors'],
      ['Backup', '/system/backup'],
      ['Logs', '/system/logs'],
    ]);
  });

  it('lists Updates under System only inside the desktop app', () => {
    renderShell(['/system/logs']);
    expect(screen.queryByRole('link', { name: 'Updates' })).not.toBeInTheDocument();
    cleanup();

    window.coppiceDesktop = { pickDirectory: vi.fn(async () => null), platform: 'linux' };
    try {
      renderShell(['/system/logs']);
      expect(screen.getByRole('link', { name: 'Updates' })).toHaveAttribute(
        'href',
        '/system/updates',
      );
    } finally {
      delete window.coppiceDesktop;
    }
  });

  it('lists Browser under System only inside the desktop app', () => {
    renderShell(['/boards']);
    const work = screen.getByTestId('nav-zone-work');
    expect(within(work).queryByRole('link', { name: 'Browser' })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'System' }));
    expect(screen.queryByRole('link', { name: 'Browser' })).not.toBeInTheDocument();
    cleanup();

    window.coppiceDesktop = { pickDirectory: vi.fn(async () => null), platform: 'linux' };
    try {
      renderShell(['/boards']);
      expect(within(screen.getByTestId('nav-zone-work')).queryByRole('link', { name: 'Browser' })).not.toBeInTheDocument();
      fireEvent.click(screen.getByRole('button', { name: 'System' }));
      const system = screen.getByTestId('nav-group-system');
      expect(within(system).getByRole('link', { name: 'Browser' })).toHaveAttribute(
        'href',
        '/browser',
      );
    } finally {
      delete window.coppiceDesktop;
    }
  });

  it('opens System when the Browser page is open', () => {
    window.coppiceDesktop = { pickDirectory: vi.fn(async () => null), platform: 'linux' };
    try {
      renderShell(['/browser']);
      expect(screen.getByRole('button', { name: 'System' })).toHaveAttribute(
        'aria-expanded',
        'true',
      );
      expect(screen.getByRole('link', { name: 'Browser' })).toHaveAttribute('aria-current', 'page');
    } finally {
      delete window.coppiceDesktop;
    }
  });

  it('opens System on /settings/usage but keeps Repositories in the work zone', () => {
    renderShell(['/settings/usage']);

    expect(screen.getByRole('button', { name: 'System' })).toHaveAttribute(
      'aria-expanded',
      'true',
    );
    expect(screen.getByRole('link', { name: 'Usage' })).toHaveAttribute(
      'aria-current',
      'page',
    );
    cleanup();

    renderShell(['/settings/repositories']);
    expect(screen.getByRole('button', { name: 'System' })).toHaveAttribute(
      'aria-expanded',
      'false',
    );
    expect(screen.getByRole('link', { name: 'Repositories' })).toHaveAttribute(
      'aria-current',
      'page',
    );
    expect(
      within(screen.getByTestId('nav-zone-work')).getByRole('link', {
        name: 'Repositories',
      }),
    ).toBeInTheDocument();
  });

  it('hides System, Settings, and Usage from members', () => {
    sessionState.user = { ...sessionState.user, role: 'member' };

    renderShell(['/boards']);

    const work = screen.getByTestId('nav-zone-work');
    expect(
      within(work)
        .getAllByRole('link')
        .map((link) => link.textContent?.trim()),
    ).toEqual(['Boards', 'Chat', 'Agents', 'Knowledge', 'Repositories']);

    const footer = screen.getByTestId('nav-zone-footer');
    expect(within(footer).queryByRole('button', { name: 'System' })).not.toBeInTheDocument();
    expect(within(footer).getByRole('button', { name: 'Help' })).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'Settings' })).not.toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'Usage' })).not.toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'Plugins' })).not.toBeInTheDocument();
  });

  it('expands the rail and opens System or Help from collapsed icons', () => {
    renderShell(['/boards']);
    fireEvent.click(screen.getByRole('button', { name: 'Collapse sidebar' }));

    expect(screen.getByTestId('app-shell-sidebar')).toHaveAttribute(
      'data-collapsed',
      'true',
    );
    expect(screen.getByTestId('nav-zone-work').querySelectorAll('a')).toHaveLength(6);
    expect(screen.getByTestId('nav-group-system-collapsed')).toBeInTheDocument();
    expect(screen.getByTestId('nav-group-help-collapsed')).toBeInTheDocument();

    fireEvent.click(screen.getByTestId('nav-group-system-collapsed'));
    expect(screen.getByTestId('app-shell-sidebar')).toHaveAttribute(
      'data-collapsed',
      'false',
    );
    expect(screen.getByRole('button', { name: 'System' })).toHaveAttribute(
      'aria-expanded',
      'true',
    );
  });

  it('opens Documentation in a new tab and never marks it active', () => {
    renderShell(['/help/shortcuts']);

    const docs = screen.getByRole('link', { name: 'Documentation' });
    expect(docs).toHaveAttribute('href', 'https://getcoppice.app/docs');
    expect(docs).toHaveAttribute('target', '_blank');
    expect(docs).toHaveAttribute('rel', 'noreferrer');
    expect(docs).not.toHaveAttribute('aria-current');
    expect(screen.getByRole('link', { name: 'Keyboard shortcuts' })).toHaveAttribute(
      'aria-current',
      'page',
    );
    expect(screen.getByRole('link', { name: 'About' })).toHaveAttribute('href', '/help/about');
    expect(screen.getByRole('button', { name: 'Help' })).toHaveAttribute('aria-expanded', 'true');
  });

  it('marks About active on /help/about', () => {
    renderShell(['/help/about']);
    expect(screen.getByRole('link', { name: 'About' })).toHaveAttribute('aria-current', 'page');
    expect(screen.getByRole('button', { name: 'Help' })).toHaveAttribute('aria-expanded', 'true');
  });

});
