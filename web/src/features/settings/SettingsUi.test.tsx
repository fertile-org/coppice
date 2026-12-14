import '@testing-library/jest-dom/vitest';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ApiError } from '../../lib/api';
import { TEXT_SIZE_STORAGE_KEY } from '../theme/textSize';
import { TextSizeProvider } from '../theme/TextSizeProvider';
import { SettingsPage } from './SettingsPage';

const mocks = vi.hoisted(() => ({
  apiFetch: vi.fn(),
}));

vi.mock('../../lib/api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../../lib/api')>()),
  apiFetch: mocks.apiFetch,
}));

vi.mock('../auth/useSession', () => ({
  useSession: () => ({ user: { role: 'admin' }, loading: false }),
}));

vi.mock('./TomlEditor', () => ({
  TomlEditor: ({ value }: { value: string }) => (
    <textarea aria-label="config.toml" value={value} readOnly />
  ),
}));

const disk = {
  path: '/tmp/coppice/config.toml',
  text: '[logs]\nretention_days = 7\n',
  revision: 'rev-1',
  backupAvailable: false,
};

function setting(overrides: Record<string, unknown>) {
  return {
    group: 'Logs',
    description: 'A setting.',
    defaultLabel: null,
    restart: false,
    value: null,
    ...overrides,
  };
}

const ui = {
  path: disk.path,
  revision: 'rev-1',
  backupAvailable: false,
  fileError: null,
  settings: [
    setting({
      key: 'logs.retention_days',
      path: ['logs', 'retention_days'],
      description: 'How many days of logs to keep.',
      kind: { type: 'integerChoice', options: [3, 7, 14, 30] },
      default: 14,
      value: 7,
      restart: false,
    }),
    setting({
      key: 'git.push_enabled',
      path: ['git', 'push_enabled'],
      group: 'Git',
      description: 'Lets Coppice push branches.',
      kind: { type: 'bool' },
      default: false,
      restart: true,
    }),
    setting({
      key: 'agent.worker_count',
      path: ['agent', 'worker_count'],
      group: 'Agent',
      description: 'Total cap on agent jobs.',
      kind: { type: 'integer', min: 1, max: null },
      default: 8,
      restart: false,
    }),
    setting({
      key: 'storage.run_artifacts_retention_days',
      path: ['storage', 'run_artifacts_retention_days'],
      group: 'Storage',
      description: 'Days a finished run keeps artifacts.',
      kind: { type: 'integer', min: 1, max: null },
      default: 30,
      restart: true,
    }),
    setting({
      key: 'agent.connectors.opencode.enabled',
      path: ['agent', 'connectors', 'opencode', 'enabled'],
      group: 'Connectors · OpenCode',
      description: 'Turns OpenCode on or off.',
      kind: { type: 'optionalBool', unsetLabel: 'Automatic' },
      default: null,
      defaultLabel: 'Automatic',
      restart: false,
    }),
    setting({
      key: 'keybindings.palette.open',
      path: ['keybindings', 'palette.open'],
      group: 'Keyboard shortcuts',
      description: 'palette.open',
      kind: { type: 'shortcut' },
      default: ['Mod+K'],
      restart: false,
    }),
  ],
};

function jsonResponse(body: unknown, status = 200) {
  return {
    ok: status >= 200 && status < 300,
    status,
    json: async () => body,
    text: async () => JSON.stringify(body),
  };
}

function renderPage() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <TextSizeProvider>
        <MemoryRouter>
          <SettingsPage />
        </MemoryRouter>
      </TextSizeProvider>
    </QueryClientProvider>,
  );
}

function batchPuts() {
  return mocks.apiFetch.mock.calls
    .filter(([path]) => path === '/api/settings/config/values')
    .map(([, init]) => JSON.parse((init as RequestInit).body as string));
}

describe('Settings UI mode', () => {
  beforeEach(() => {
    localStorage.clear();
    mocks.apiFetch.mockReset();
    let revision = 'rev-1';
    mocks.apiFetch.mockImplementation((path: string, init?: RequestInit) => {
      if (path === '/api/settings/config') return jsonResponse(disk);
      if (path === '/api/settings/config/ui') return jsonResponse({ ...ui, revision });
      if (path === '/api/keybindings') return jsonResponse({ overrides: {}, warnings: [] });
      if (path === '/api/settings/config/values' && init?.method === 'PUT') {
        revision = 'rev-2';
        return jsonResponse({
          revision,
          restartRequired: false,
          restartSettings: [],
          backupAvailable: true,
        });
      }
      throw new Error(`unexpected ${path}`);
    });
  });

  afterEach(() => {
    delete window.coppiceDesktop;
    localStorage.clear();
  });

  it('opens in UI mode and shows defaults for keys the file does not set', async () => {
    renderPage();

    const push = await screen.findByTestId('setting-git.push_enabled');
    expect(within(push).getByRole('switch')).not.toBeChecked();
    expect(within(push).queryByText('Modified')).not.toBeInTheDocument();
    expect(within(push).queryByRole('button', { name: /Reset/ })).not.toBeInTheDocument();
    expect(
      within(screen.getByTestId('setting-agent.worker_count')).getByRole('spinbutton'),
    ).toHaveValue(8);
    expect(screen.getByRole('switch', { name: 'Edit as TOML' })).not.toBeChecked();
    expect(screen.queryByRole('textbox', { name: 'config.toml' })).not.toBeInTheDocument();
    expect(screen.getByTestId('config-path')).toHaveTextContent(disk.path);
  });

  it('puts search in the Settings title row and has no Browser clear section', async () => {
    window.coppiceDesktop = {
      pickDirectory: async () => null,
      agentBrowser: { clearData: vi.fn() } as never,
    };
    renderPage();

    const heading = await screen.findByRole('heading', { name: 'Settings' });
    const search = screen.getByRole('searchbox', { name: 'Search settings' });
    const toml = screen.getByRole('switch', { name: 'Edit as TOML' });
    expect(heading.compareDocumentPosition(search) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(search.compareDocumentPosition(toml) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(screen.queryByTestId('agent-browser-clear')).not.toBeInTheDocument();
    expect(screen.queryByRole('region', { name: 'Browser' })).not.toBeInTheDocument();
  });

  it('shows the Appearance text size control and updates it right away', async () => {
    renderPage();

    const control = await screen.findByTestId('text-size-control');
    const defaultBtn = within(control).getByRole('button', { name: 'Default' });
    expect(defaultBtn).toHaveAttribute('aria-pressed', 'true');
    const defaultRoot = document.documentElement.style.fontSize;
    expect(defaultRoot).toMatch(/17\.14/);
    expect(screen.getByTestId('text-size-preview')).toBeVisible();

    fireEvent.click(within(control).getByRole('button', { name: 'Large' }));
    expect(within(control).getByRole('button', { name: 'Large' })).toHaveAttribute(
      'aria-pressed',
      'true',
    );
    expect(defaultBtn).toHaveAttribute('aria-pressed', 'false');
    expect(localStorage.getItem(TEXT_SIZE_STORAGE_KEY)).toBe('16');
    expect(document.documentElement.style.fontSize).not.toBe(defaultRoot);
    expect(document.documentElement.style.fontSize).toMatch(/18\.28/);

    fireEvent.click(await screen.findByRole('switch', { name: 'Edit as TOML' }));
    expect(screen.getByTestId('text-size-control')).toBeVisible();
    expect(
      within(screen.getByTestId('text-size-control')).getByRole('button', {
        name: 'Large',
      }),
    ).toHaveAttribute('aria-pressed', 'true');
  });

  it('keeps edits in a draft until Save and Discard restores saved values', async () => {
    renderPage();

    const retention = await screen.findByTestId('setting-logs.retention_days');
    expect(within(retention).getByText('Modified')).toBeVisible();
    expect(within(retention).getByText('Applies right away')).toBeVisible();
    fireEvent.click(
      within(retention).getByRole('button', {
        name: 'Reset logs.retention_days',
      }),
    );
    expect(batchPuts()).toEqual([]);
    expect(within(retention).getByText('● Unsaved')).toBeVisible();
    expect(screen.getByRole('region', { name: 'Unsaved settings' })).toHaveTextContent(
      '1 unsaved change',
    );

    fireEvent.click(screen.getByRole('button', { name: 'Discard' }));
    expect(within(retention).queryByText('● Unsaved')).not.toBeInTheDocument();
    expect(screen.queryByRole('region', { name: 'Unsaved settings' })).not.toBeInTheDocument();
    expect(batchPuts()).toEqual([]);
  });

  it('saves multiple edits in one batch and shows Saved and applied for live keys', async () => {
    renderPage();

    const retention = await screen.findByTestId('setting-logs.retention_days');
    fireEvent.click(
      within(retention).getByRole('button', { name: 'Reset logs.retention_days' }),
    );

    const workers = within(screen.getByTestId('setting-agent.worker_count')).getByRole(
      'spinbutton',
    );
    fireEvent.change(workers, { target: { value: '4' } });
    fireEvent.keyDown(workers, { key: 'Enter' });
    expect(batchPuts()).toEqual([]);
    expect(screen.getByRole('region', { name: 'Unsaved settings' })).toHaveTextContent(
      '2 unsaved changes',
    );

    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() =>
      expect(batchPuts()).toEqual([
        {
          changes: [
            { path: ['logs', 'retention_days'], value: null },
            { path: ['agent', 'worker_count'], value: 4 },
          ],
          baseRevision: 'rev-1',
        },
      ]),
    );
    expect(await screen.findByRole('status')).toHaveTextContent('Saved and applied.');
  });

  it('names restart settings after Save when the batch needs a restart', async () => {
    mocks.apiFetch.mockImplementation((path: string, init?: RequestInit) => {
      if (path === '/api/settings/config') return jsonResponse(disk);
      if (path === '/api/settings/config/ui') return jsonResponse(ui);
      if (path === '/api/keybindings') return jsonResponse({ overrides: {}, warnings: [] });
      if (path === '/api/settings/config/values' && init?.method === 'PUT') {
        return jsonResponse({
          revision: 'rev-2',
          restartRequired: true,
          restartSettings: [
            {
              key: 'storage.run_artifacts_retention_days',
              label: 'Run artifacts retention days',
            },
          ],
          backupAvailable: true,
        });
      }
      throw new Error(`unexpected ${path}`);
    });
    renderPage();

    const retention = await screen.findByTestId('setting-storage.run_artifacts_retention_days');
    const input = within(retention).getByRole('spinbutton');
    fireEvent.change(input, { target: { value: '14' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));

    expect(await screen.findByRole('status')).toHaveTextContent(
      'Saved. Restart Coppice to apply: Run artifacts retention days.',
    );
  });

  it('keeps the draft on a 409 conflict', async () => {
    mocks.apiFetch.mockImplementation((path: string, init?: RequestInit) => {
      if (path === '/api/settings/config') return jsonResponse(disk);
      if (path === '/api/settings/config/ui') return jsonResponse(ui);
      if (path === '/api/keybindings') return jsonResponse({ overrides: {}, warnings: [] });
      if (path === '/api/settings/config/values' && init?.method === 'PUT') {
        return Promise.reject(
          new ApiError(409, JSON.stringify({ text: 'other', revision: 'rev-other' })),
        );
      }
      throw new Error(`unexpected ${path}`);
    });
    renderPage();

    const push = await screen.findByTestId('setting-git.push_enabled');
    fireEvent.click(within(push).getByRole('switch'));
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'config.toml changed since you opened it. Your edits are kept — review them and click Save again.',
    );
    expect(within(push).getByText('● Unsaved')).toBeVisible();
    expect(screen.getByRole('region', { name: 'Unsaved settings' })).toBeVisible();
  });

  it('names shortcuts and drafts several keys as a list', async () => {
    renderPage();

    const row = await screen.findByTestId('setting-keybindings.palette.open');
    expect(within(row).getByText('Open command palette')).toBeVisible();
    const input = within(row).getByRole('textbox');
    expect(input).toHaveValue('Mod+K');
    fireEvent.change(input, { target: { value: 'Mod+P or Mod+K' } });
    fireEvent.blur(input);

    expect(batchPuts()).toEqual([]);
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() =>
      expect(batchPuts()).toEqual([
        {
          changes: [
            {
              path: ['keybindings', 'palette.open'],
              value: ['Mod+P', 'Mod+K'],
            },
          ],
          baseRevision: 'rev-1',
        },
      ]),
    );
  });

  it('shows why a value was refused', async () => {
    mocks.apiFetch.mockImplementation((path: string, init?: RequestInit) => {
      if (path === '/api/settings/config') return jsonResponse(disk);
      if (path === '/api/settings/config/ui') return jsonResponse(ui);
      if (path === '/api/settings/config/values' && init?.method === 'PUT') {
        return Promise.reject(
          new ApiError(
            400,
            JSON.stringify({
              message: 'Set git.push_enabled to true or false.',
            }),
          ),
        );
      }
      throw new Error(`unexpected ${path}`);
    });
    renderPage();

    const push = await screen.findByTestId('setting-git.push_enabled');
    fireEvent.click(within(push).getByRole('switch'));
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Set git.push_enabled to true or false.',
    );
  });

  it('remembers TOML mode and shows the file there', async () => {
    renderPage();

    fireEvent.click(await screen.findByRole('switch', { name: 'Edit as TOML' }));
    expect(await screen.findByRole('textbox', { name: 'config.toml' })).toHaveValue(disk.text);
    expect(localStorage.getItem('coppice.settings.mode')).toBe('toml');
  });

  it('points to TOML mode when the file cannot be read', async () => {
    mocks.apiFetch.mockImplementation((path: string) => {
      if (path === '/api/settings/config') return jsonResponse(disk);
      if (path === '/api/settings/config/ui') {
        return jsonResponse({ ...ui, fileError: 'unclosed table' });
      }
      throw new Error(`unexpected ${path}`);
    });
    renderPage();

    expect(await screen.findByRole('alert')).toHaveTextContent(
      "config.toml can't be read: unclosed table. Turn on Edit as TOML to fix it.",
    );
    expect(
      within(screen.getByTestId('setting-git.push_enabled')).getByRole('switch'),
    ).toBeDisabled();
  });
});
