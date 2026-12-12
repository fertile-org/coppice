import '@testing-library/jest-dom/vitest';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { AddMcpServerDialog } from './AddMcpServerDialog';
import { COMPOSIO_MCP_PRESET, MCP_SERVER_COPY } from './copy';

const mocks = vi.hoisted(() => ({
  apiFetch: vi.fn(),
}));

vi.mock('../../lib/api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../../lib/api')>()),
  apiFetch: mocks.apiFetch,
}));

vi.mock('../agents/useAgents', () => ({
  useAgents: () => ({
    data: [
      { id: '00000000-0000-4000-8000-0000000000a1', name: 'Engineer', role: 'engineer', enabled: true },
      { id: '00000000-0000-4000-8000-0000000000a2', name: 'PM', role: 'pm', enabled: true },
    ],
    isLoading: false,
    isError: false,
  }),
}));

const pluginId = '00000000-0000-4000-8000-0000000000c1';

function json(body: unknown, status = 200) {
  return Promise.resolve(
    new Response(JSON.stringify(body), {
      status,
      headers: { 'Content-Type': 'application/json' },
    }),
  );
}

function renderDialog(
  mode: 'generic' | 'composio',
  onEnabled = vi.fn(),
  onClose = vi.fn(),
) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  return {
    onEnabled,
    onClose,
    ...render(
      <QueryClientProvider client={client}>
        <AddMcpServerDialog open mode={mode} onClose={onClose} onEnabled={onEnabled} />
      </QueryClientProvider>,
    ),
  };
}

describe('AddMcpServerDialog', () => {
  beforeEach(() => {
    mocks.apiFetch.mockReset();
  });

  afterEach(() => {
    cleanup();
  });

  it('validates generic name and URL before calling the API', async () => {
    renderDialog('generic');
    fireEvent.click(screen.getByRole('button', { name: MCP_SERVER_COPY.connectAndTest }));
    expect(await screen.findByRole('alert')).toHaveTextContent(MCP_SERVER_COPY.invalidName);
    expect(mocks.apiFetch).not.toHaveBeenCalled();

    fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'linear-mcp' } });
    fireEvent.change(screen.getByLabelText('Server URL'), {
      target: { value: 'mcp.linear.app' },
    });
    fireEvent.click(screen.getByRole('button', { name: MCP_SERVER_COPY.connectAndTest }));
    expect(await screen.findByRole('alert')).toHaveTextContent(MCP_SERVER_COPY.invalidUrl);
    expect(mocks.apiFetch).not.toHaveBeenCalled();
  });

  it('Composio card flow asks only for the key, then enables after a passing test', async () => {
    mocks.apiFetch.mockImplementation((path: string, init?: RequestInit) => {
      if (path === '/api/plugins/mcp-servers' && init?.method === 'POST') {
        return json({
          id: pluginId,
          pluginDirId: '00000000-0000-4000-8000-000000000001',
          relPath: 'composio',
          name: 'composio',
          version: '0.0.0',
          description: '',
          source: 'local',
          gitUrl: null,
          gitRef: null,
          gitCommit: null,
          status: 'ok',
          error: null,
          enabled: false,
          skills: [],
          mcpServers: [{ name: 'composio', kind: 'http', health: 'stopped' }],
          settings: [
            {
              key: 'X_CONSUMER_API_KEY',
              configured: true,
              source: 'setting',
              needsReentry: false,
            },
          ],
          unsupported: [],
          marketplace: null,
          external: null,
          gitRoot: null,
          agentAccess: 'explicit',
          agentIds: [],
          builderMade: false,
          publishTarget: null,
        });
      }
      if (path === `/api/plugins/${pluginId}/test`) {
        return json({
          servers: [
            {
              name: 'composio',
              kind: 'http',
              status: 'ok',
              tools: [
                {
                  name: 'GMAIL_SEND_EMAIL',
                  exposedName: 'composio__GMAIL_SEND_EMAIL',
                  description: 'Send',
                  readOnly: false,
                },
                {
                  name: 'SLACK_POST_MESSAGE',
                  exposedName: 'composio__SLACK_POST_MESSAGE',
                  description: 'Post',
                  readOnly: false,
                },
              ],
            },
          ],
        });
      }
      if (path === `/api/plugins/${pluginId}/agents` && init?.method === 'PUT') {
        return json({ mode: 'explicit', agentIds: ['00000000-0000-4000-8000-0000000000a1'] });
      }
      if (path === `/api/plugins/${pluginId}` && init?.method === 'PATCH') {
        return json({
          id: pluginId,
          pluginDirId: '00000000-0000-4000-8000-000000000001',
          relPath: 'composio',
          name: 'composio',
          version: '0.0.0',
          description: '',
          source: 'local',
          gitUrl: null,
          gitRef: null,
          gitCommit: null,
          status: 'ok',
          error: null,
          enabled: true,
          skills: [],
          mcpServers: [{ name: 'composio', kind: 'http', health: 'stopped' }],
          settings: [],
          unsupported: [],
          marketplace: null,
          external: null,
          gitRoot: null,
          agentAccess: 'explicit',
          agentIds: ['00000000-0000-4000-8000-0000000000a1'],
          builderMade: false,
          publishTarget: null,
        });
      }
      return json({ error: `unexpected ${path}` }, 500);
    });

    const { onEnabled, onClose } = renderDialog('composio');
    expect(screen.queryByLabelText('Name')).toBeNull();
    expect(screen.queryByLabelText('Server URL')).toBeNull();

    fireEvent.change(screen.getByLabelText(COMPOSIO_MCP_PRESET.keyLabel), {
      target: { value: 'sk-test' },
    });
    fireEvent.click(screen.getByRole('button', { name: MCP_SERVER_COPY.connectAndTest }));

    await waitFor(() => {
      expect(screen.getByText(/Connected\. 2 tools found/)).toBeVisible();
    });

    const createCall = mocks.apiFetch.mock.calls.find(
      ([path]) => path === '/api/plugins/mcp-servers',
    );
    expect(JSON.parse(String(createCall?.[1]?.body))).toEqual({
      name: 'composio',
      url: 'https://connect.composio.dev/mcp',
      headers: { 'x-consumer-api-key': 'sk-test' },
    });

    fireEvent.click(screen.getByRole('checkbox', { name: 'Engineer' }));
    fireEvent.click(screen.getByRole('button', { name: MCP_SERVER_COPY.enablePlugin }));

    await waitFor(() => {
      expect(onEnabled).toHaveBeenCalledWith('composio', ['Engineer']);
      expect(onClose).toHaveBeenCalled();
    });
  });

  it('keeps the dialog on the test step when Test fails', async () => {
    mocks.apiFetch.mockImplementation((path: string, init?: RequestInit) => {
      if (path === '/api/plugins/mcp-servers' && init?.method === 'POST') {
        return json({
          id: pluginId,
          pluginDirId: '00000000-0000-4000-8000-000000000001',
          relPath: 'composio',
          name: 'composio',
          version: '0.0.0',
          description: '',
          source: 'local',
          gitUrl: null,
          gitRef: null,
          gitCommit: null,
          status: 'ok',
          error: null,
          enabled: false,
          skills: [],
          mcpServers: [{ name: 'composio', kind: 'http', health: 'stopped' }],
          settings: [],
          unsupported: [],
          marketplace: null,
          external: null,
          gitRoot: null,
          agentAccess: 'explicit',
          agentIds: [],
          builderMade: false,
          publishTarget: null,
        });
      }
      if (path === `/api/plugins/${pluginId}/test`) {
        return json({
          servers: [
            {
              name: 'composio',
              kind: 'http',
              status: 'error',
              error: 'The server rejected the key (401).',
              tools: [],
            },
          ],
        });
      }
      if (path === `/api/plugins/${pluginId}/settings` && init?.method === 'PUT') {
        return json({
          id: pluginId,
          pluginDirId: '00000000-0000-4000-8000-000000000001',
          relPath: 'composio',
          name: 'composio',
          version: '0.0.0',
          description: '',
          source: 'local',
          gitUrl: null,
          gitRef: null,
          gitCommit: null,
          status: 'ok',
          error: null,
          enabled: false,
          skills: [],
          mcpServers: [],
          settings: [],
          unsupported: [],
          marketplace: null,
          external: null,
          gitRoot: null,
          agentAccess: 'explicit',
          agentIds: [],
          builderMade: false,
          publishTarget: null,
        });
      }
      return json({ error: `unexpected ${path}` }, 500);
    });

    renderDialog('composio');
    fireEvent.change(screen.getByLabelText(COMPOSIO_MCP_PRESET.keyLabel), {
      target: { value: 'bad-key' },
    });
    fireEvent.click(screen.getByRole('button', { name: MCP_SERVER_COPY.connectAndTest }));

    expect(await screen.findByRole('alert')).toHaveTextContent(/401/);
    expect(screen.getByRole('button', { name: MCP_SERVER_COPY.saveAndTest })).toBeVisible();
    expect(screen.getByRole('button', { name: MCP_SERVER_COPY.closeFixLater })).toBeVisible();
    expect(within(screen.getByRole('dialog')).queryByText(MCP_SERVER_COPY.enablePlugin)).toBeNull();
  });
});
