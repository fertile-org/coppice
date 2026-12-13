import '@testing-library/jest-dom/vitest';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ToastProvider } from '../../components/ToastProvider';
import { SessionContext, type SessionContextValue } from '../auth/useSession';
import { ThemeProvider } from '../theme/ThemeProvider';
import { INIT_COPY } from './copy';
import { InitWizard } from './InitWizard';
import { InitWizardOffer } from './InitWizardOffer';
const previewReady = {
  presetId: 'starter',
  status: 'ready',
  connectors: [{ id: 'claude-code', displayName: 'Claude Code' }],
  members: [
    { presetKey: 'pm', name: 'PM', role: 'PM' },
    { presetKey: 'tech_lead', name: 'Technical Lead', role: 'Technical Lead' },
    { presetKey: 'backend_engineer', name: 'Backend Engineer', role: 'Backend Engineer' },
    { presetKey: 'frontend_engineer', name: 'Frontend Engineer', role: 'Frontend Engineer' },
    { presetKey: 'qc', name: 'QC', role: 'QC' },
  ],
};

const inspectedReady = {
  suggestedName: 'demo',
  remoteUrl: 'https://example.com/demo.git',
  defaultBranch: 'main',
  verificationStatus: 'ready',
  verificationError: null,
};

function jsonResponse(body: unknown, status = 200) {
  return Promise.resolve(
    new Response(JSON.stringify(body), {
      status,
      headers: { 'Content-Type': 'application/json' },
    }),
  );
}

function renderWizard() {
  const onSkip = vi.fn();
  const onCreated = vi.fn();
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <InitWizard open onSkip={onSkip} onCreated={onCreated} />
    </QueryClientProvider>,
  );
  return { onSkip, onCreated };
}

function defaultFetchMock(path: string, init?: RequestInit) {
  if (path === '/api/repos/inspect-path') return jsonResponse(inspectedReady);
  if (path === '/api/init' && init?.method === 'POST') {
    return jsonResponse({
      boardId: '00000000-0000-4000-8000-0000000000b1',
      repositoryId: '00000000-0000-4000-8000-0000000000b2',
      connectorId: 'claude-code',
      connectorDisplayName: 'Claude Code',
      connectorTurnedOn: true,
      agents: [],
    });
  }
  if (path === '/api/init') return jsonResponse(previewReady);
  if (path === '/api/connectors') {
    return jsonResponse({
      items: [{ id: 'claude-code', displayName: 'Claude Code', readiness: 'ready', enabled: true }],
    });
  }
  if (path.match(/\/api\/tools\/connectors\/[^/]+$/) && init?.method === 'PATCH') {
    return jsonResponse({
      id: 'claude-code',
      displayName: 'Claude Code',
      enabled: true,
      cli: { found: true, path: '/usr/bin/claude', probe: { status: 'ok', detail: '1.0' } },
      auth: { status: 'detected', envSet: [], pathsFound: [] },
      authHint: '',
      docsUrl: '',
      lastRun: null,
      lastCheck: null,
      probedAt: '2026-10-03T10:00:00Z',
      readiness: 'ready',
    });
  }
  if (path.includes('/model-providers') && !path.includes('/models')) {
    return jsonResponse({ items: [{ id: 'anthropic' }] });
  }
  if (path.includes('/models')) {
    return jsonResponse({
      items: [
        { id: 'claude-opus', name: 'claude-opus' },
        { id: 'claude-sonnet', name: 'claude-sonnet' },
      ],
    });
  }
  return jsonResponse([]);
}

describe('InitWizard', () => {
  const fetchMock = vi.fn();

  beforeEach(() => {
    localStorage.clear();
    fetchMock.mockReset();
    fetchMock.mockImplementation(defaultFetchMock);
    vi.stubGlobal('fetch', fetchMock);
    window.coppiceDesktop = {
      pickDirectory: () => Promise.resolve('/tmp/demo'),
    };
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    delete window.coppiceDesktop;
  });

  it('skips without creating anything', async () => {
    const { onSkip } = renderWizard();
    expect(await screen.findByRole('heading', { name: INIT_COPY.title })).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: INIT_COPY.skip }));
    expect(onSkip).toHaveBeenCalledOnce();
    expect(postCount()).toBe(0);
  });

  it('does not create until the last step is confirmed', async () => {
    const { onCreated } = renderWizard();
    fireEvent.click(await screen.findByRole('button', { name: INIT_COPY.browse }));
    expect(await screen.findByDisplayValue('/tmp/demo')).toBeInTheDocument();
    expect(await screen.findByDisplayValue('demo')).toBeInTheDocument();
    const next = screen.getByRole('button', { name: INIT_COPY.next });
    await waitFor(() => expect(next).toBeEnabled());
    fireEvent.click(next);
    expect(screen.getByRole('heading', { name: INIT_COPY.board })).toBeInTheDocument();
    expect(screen.getByLabelText(INIT_COPY.name)).toHaveValue('demo');
    expect(postCount()).toBe(0);

    fireEvent.click(screen.getByRole('button', { name: INIT_COPY.next }));
    expect(screen.getByLabelText('Agent CLI')).toHaveValue('claude-code');
    expect(postCount()).toBe(0);
    expect(document.body.textContent).not.toMatch(/mock|fake/i);

    fireEvent.click(screen.getByRole('button', { name: INIT_COPY.create }));
    await waitFor(() => expect(onCreated).toHaveBeenCalledOnce());
    expect(postCount()).toBe(1);
    const body = JSON.parse(String(postCall()?.[1]?.body));
    expect(body).toEqual({
      presetId: 'starter',
      boardName: 'demo',
      connectorId: 'claude-code',
      repository: {
        name: 'demo',
        localPath: '/tmp/demo',
        remoteUrl: 'https://example.com/demo.git',
        defaultBranch: 'main',
      },
    });
    expect(onCreated).toHaveBeenCalledWith({
      boardId: '00000000-0000-4000-8000-0000000000b1',
      connectorTurnedOn: true,
      connectorDisplayName: 'Claude Code',
    });
  });

  it('sends apply-all model fields and a per-member override', async () => {
    const { onCreated } = await goToTeamStep();
    const model = await screen.findByLabelText(INIT_COPY.model);
    await waitFor(() => expect(model).toBeInstanceOf(HTMLSelectElement));
    fireEvent.change(model, {
      target: { value: `${'anthropic'}\u001fclaude-opus` },
    });

    fireEvent.click(screen.getByText(INIT_COPY.customizePerMember));
    const qcModel = screen.getByLabelText('QC model');
    fireEvent.change(qcModel, {
      target: { value: `${'anthropic'}\u001fclaude-sonnet` },
    });

    fireEvent.click(screen.getByRole('button', { name: INIT_COPY.create }));
    await waitFor(() => expect(onCreated).toHaveBeenCalledOnce());
    const body = JSON.parse(String(postCall()?.[1]?.body));
    expect(body.connectorId).toBe('claude-code');
    expect(body.modelProvider).toBe('anthropic');
    expect(body.model).toBe('claude-opus');
    expect(body.memberOverrides).toEqual([
      {
        presetKey: 'qc',
        modelProvider: 'anthropic',
        model: 'claude-sonnet',
      },
    ]);
  });

  it('member CLI override defaults to that CLI and does not inherit the team model', async () => {
    fetchMock.mockImplementation((path: string, init?: RequestInit) => {
      if (path === '/api/init') {
        if (init?.method === 'POST') {
          return jsonResponse({
            boardId: '00000000-0000-4000-8000-0000000000b1',
            repositoryId: '00000000-0000-4000-8000-0000000000b2',
            connectorId: 'claude-code',
            connectorDisplayName: 'Claude Code',
            connectorTurnedOn: true,
            agents: [],
          });
        }
        return jsonResponse({
          ...previewReady,
          connectors: [
            { id: 'claude-code', displayName: 'Claude Code' },
            { id: 'cursor', displayName: 'Cursor' },
          ],
        });
      }
      if (path.match(/\/api\/tools\/connectors\/[^/]+$/) && init?.method === 'PATCH') {
        const id = String(path).split('/').pop();
        return jsonResponse(
          toolConnectorStatus({
            id: id ?? 'claude-code',
            displayName: id === 'cursor' ? 'Cursor' : 'Claude Code',
            readiness: 'ready',
            found: true,
          }),
        );
      }
      if (path.includes('/model-providers') && !path.includes('/models')) {
        if (path.includes('cursor')) return jsonResponse({ items: [{ id: 'cursor' }] });
        return jsonResponse({ items: [{ id: 'anthropic' }] });
      }
      if (path.includes('/models')) {
        if (path.includes('cursor')) {
          return jsonResponse({ items: [{ id: 'composer', name: 'composer' }] });
        }
        return jsonResponse({
          items: [
            { id: 'claude-opus', name: 'claude-opus' },
            { id: 'claude-sonnet', name: 'claude-sonnet' },
          ],
        });
      }
      return defaultFetchMock(path, init);
    });
    const { onCreated } = await goToTeamStep();
    const teamModel = await screen.findByLabelText(INIT_COPY.model);
    await waitFor(() => expect(teamModel).toBeInstanceOf(HTMLSelectElement));
    fireEvent.change(teamModel, {
      target: { value: `${'anthropic'}\u001fclaude-opus` },
    });

    fireEvent.click(screen.getByText(INIT_COPY.customizePerMember));
    fireEvent.change(screen.getByLabelText('QC CLI'), { target: { value: 'cursor' } });
    expect(screen.getByLabelText('QC model')).toHaveValue('__default__');
    await waitFor(() =>
      expect(screen.getByLabelText('QC model')).toHaveTextContent(/composer|Cursor's default/),
    );

    fireEvent.click(screen.getByRole('button', { name: INIT_COPY.create }));
    await waitFor(() => expect(onCreated).toHaveBeenCalledOnce());
    const body = JSON.parse(String(postCall()?.[1]?.body));
    expect(body.model).toBe('claude-opus');
    expect(body.memberOverrides).toEqual([
      {
        presetKey: 'qc',
        connectorId: 'cursor',
        modelProvider: '',
        model: '',
      },
    ]);
  });

  it('creates without a CLI when none are ready', async () => {
    fetchMock.mockImplementation((path: string, init?: RequestInit) => {
      if (path === '/api/repos/inspect-path') return jsonResponse(inspectedReady);
      if (path === '/api/init' && init?.method === 'POST') {
        return jsonResponse({
          boardId: '00000000-0000-4000-8000-0000000000b1',
          repositoryId: '00000000-0000-4000-8000-0000000000b2',
          connectorId: '',
          connectorDisplayName: '',
          connectorTurnedOn: false,
          agents: [],
        });
      }
      if (path === '/api/init') {
        return jsonResponse({ ...previewReady, status: 'none', connectors: [] });
      }
      if (path === '/api/connectors') {
        return jsonResponse({
          items: [
            connectorItem({
              id: 'claude-code',
              displayName: 'Claude Code',
              readiness: 'found_not_signed_in',
            }),
            connectorItem({
              id: 'codex',
              displayName: 'Codex',
              readiness: 'not_on_path',
            }),
            connectorItem({
              id: 'kilo-code',
              displayName: 'Kilo Code',
              readiness: 'found',
            }),
            connectorItem({
              id: 'mock',
              displayName: 'Mock',
              readiness: 'ready',
            }),
          ],
        });
      }
      return jsonResponse([]);
    });
    const { onCreated } = await goToTeamStep();
    expect(await screen.findByText(INIT_COPY.noReady)).toBeInTheDocument();
    expect(screen.getByText('Found, not signed in')).toBeInTheDocument();
    expect(
      screen.getByText('Sign in to Claude Code in your terminal before this agent runs a ticket.'),
    ).toBeInTheDocument();
    expect(screen.getByText('Not on your PATH')).toBeInTheDocument();
    expect(screen.getByText('Installed')).toBeInTheDocument();
    expect(
      screen.getByText(
        "Coppice can't check this sign-in without using your plan. A run will show an error if you're signed out.",
      ),
    ).toBeInTheDocument();
    expect(screen.queryByText('Mock')).not.toBeInTheDocument();
    expect(screen.queryByLabelText('Agent CLI')).not.toBeInTheDocument();
    const install = screen.getByRole('link', { name: INIT_COPY.installGuide });
    expect(install).toHaveAttribute('href', 'https://getcoppice.app/docs/providers');
    const create = screen.getByRole('button', { name: INIT_COPY.createWithoutCli });
    expect(create).toBeEnabled();
    fireEvent.click(create);
    await waitFor(() => expect(onCreated).toHaveBeenCalledOnce());
    const body = JSON.parse(String(postCall()?.[1]?.body));
    expect(body.connectorId).toBeUndefined();
    expect(body.memberOverrides).toBeUndefined();
  });

  it('Check again refreshes status and enables Create once a CLI is ready', async () => {
    let previewStatus: 'none' | 'ready' = 'none';
    let claudeReady = false;
    const checkDeferred = deferredJson(
      toolConnectorStatus({
        id: 'claude-code',
        displayName: 'Claude Code',
        readiness: 'ready',
        found: true,
      }),
    );
    fetchMock.mockImplementation((path: string, init?: RequestInit) => {
      if (path === '/api/repos/inspect-path') return jsonResponse(inspectedReady);
      if (path === '/api/init' && init?.method === 'POST') {
        return jsonResponse({
          boardId: '00000000-0000-4000-8000-0000000000b1',
          repositoryId: '00000000-0000-4000-8000-0000000000b2',
          connectorId: 'claude-code',
          connectorDisplayName: 'Claude Code',
          connectorTurnedOn: true,
          agents: [],
        });
      }
      if (path === '/api/init') {
        if (previewStatus === 'ready') return jsonResponse(previewReady);
        return jsonResponse({ ...previewReady, status: 'none', connectors: [] });
      }
      if (path === '/api/connectors') {
        return jsonResponse({
          items: [
            connectorItem({
              id: 'claude-code',
              displayName: 'Claude Code',
              readiness: claudeReady ? 'ready' : 'found_not_signed_in',
            }),
            connectorItem({
              id: 'codex',
              displayName: 'Codex',
              readiness: 'not_on_path',
            }),
          ],
        });
      }
      if (path === '/api/tools/connectors/claude-code/check' && init?.method === 'POST') {
        return checkDeferred.promise;
      }
      if (path.startsWith('/api/tools/connectors/') && init?.method === 'POST') {
        return jsonResponse(
          toolConnectorStatus({
            id: 'codex',
            displayName: 'Codex',
            readiness: 'not_on_path',
            found: false,
          }),
        );
      }
      if (path.match(/\/api\/tools\/connectors\/[^/]+$/) && init?.method === 'PATCH') {
        return jsonResponse(
          toolConnectorStatus({
            id: 'claude-code',
            displayName: 'Claude Code',
            readiness: 'ready',
            found: true,
          }),
        );
      }
      if (path.includes('/model-providers') && !path.includes('/models')) {
        return jsonResponse({ items: [{ id: 'anthropic' }] });
      }
      if (path.includes('/models')) {
        return jsonResponse({ items: [{ id: 'claude-opus', name: 'claude-opus' }] });
      }
      return jsonResponse([]);
    });
    const { onCreated } = await goToTeamStep();
    expect(await screen.findByText('Claude Code')).toBeInTheDocument();
    const checkAgain = screen.getByRole('button', { name: INIT_COPY.checkAgain });
    fireEvent.click(checkAgain);
    fireEvent.click(checkAgain);
    expect(await screen.findByRole('button', { name: INIT_COPY.checkingAgain })).toBeDisabled();
    await waitFor(() =>
      expect(
        fetchMockCalls().filter(
          (call) =>
            call[0] === '/api/tools/connectors/claude-code/check' && call[1]?.method === 'POST',
        ),
      ).toHaveLength(1),
    );
    claudeReady = true;
    previewStatus = 'ready';
    checkDeferred.resolve();
    expect(await screen.findByLabelText('Agent CLI')).toHaveValue('claude-code');
    const create = screen.getByRole('button', { name: INIT_COPY.create });
    await waitFor(() => expect(create).toBeEnabled());
    fireEvent.click(create);
    await waitFor(() => expect(onCreated).toHaveBeenCalledOnce());
  });

  it('refuses a folder that is not a git checkout', async () => {
    fetchMock.mockImplementation((path: string) => {
      if (path === '/api/repos/inspect-path') {
        return jsonResponse({
          ...inspectedReady,
          suggestedName: null,
          remoteUrl: null,
          defaultBranch: null,
          verificationStatus: 'not_git_repo',
        });
      }
      if (path === '/api/init') return jsonResponse(previewReady);
      if (path === '/api/connectors') return jsonResponse({ items: [] });
      return jsonResponse([]);
    });
    renderWizard();
    fireEvent.click(await screen.findByRole('button', { name: INIT_COPY.browse }));
    expect(await screen.findByText(INIT_COPY.notGitRepo)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: INIT_COPY.next })).toBeDisabled();
    expect(screen.queryByText("Choose a folder that's a git repository.")).not.toBeInTheDocument();
    expect(postCount()).toBe(0);
  });

  it('sends the Ready CLI picked in the dropdown', async () => {
    fetchMock.mockImplementation((path: string, init?: RequestInit) => {
      if (path === '/api/repos/inspect-path') return jsonResponse(inspectedReady);
      if (path === '/api/init' && init?.method === 'POST') {
        return jsonResponse({
          boardId: '00000000-0000-4000-8000-0000000000b1',
          repositoryId: '00000000-0000-4000-8000-0000000000b2',
          connectorId: 'claude-code',
          connectorDisplayName: 'Claude Code',
          connectorTurnedOn: true,
          agents: [],
        });
      }
      if (path === '/api/init') {
        return jsonResponse({
          ...previewReady,
          connectors: [
            { id: 'cursor', displayName: 'Cursor' },
            { id: 'claude-code', displayName: 'Claude Code' },
          ],
        });
      }
      if (path === '/api/connectors') return jsonResponse({ items: [] });
      if (path.match(/\/api\/tools\/connectors\/[^/]+$/) && init?.method === 'PATCH') {
        return jsonResponse(
          toolConnectorStatus({
            id: 'cursor',
            displayName: 'Cursor',
            readiness: 'ready',
            found: true,
          }),
        );
      }
      if (path.includes('/model-providers') && !path.includes('/models')) {
        return jsonResponse({ items: [{ id: 'cursor' }] });
      }
      if (path.includes('/models')) {
        return jsonResponse({ items: [{ id: 'composer', name: 'composer' }] });
      }
      return jsonResponse([]);
    });
    const { onCreated } = renderWizard();
    fireEvent.click(await screen.findByRole('button', { name: INIT_COPY.browse }));
    const next = screen.getByRole('button', { name: INIT_COPY.next });
    await waitFor(() => expect(next).toBeEnabled());
    fireEvent.click(next);
    fireEvent.click(screen.getByRole('button', { name: INIT_COPY.next }));
    const cli = await screen.findByLabelText('Agent CLI');
    expect(cli).toHaveValue('cursor');
    expect(screen.getByText(INIT_COPY.teamApplies)).toBeInTheDocument();
    fireEvent.change(cli, { target: { value: 'claude-code' } });
    fireEvent.click(screen.getByRole('button', { name: INIT_COPY.create }));
    await waitFor(() => expect(onCreated).toHaveBeenCalledOnce());
    const body = JSON.parse(String(postCall()?.[1]?.body));
    expect(body.connectorId).toBe('claude-code');
    expect(screen.queryByText('That folder is already registered.')).not.toBeInTheDocument();
  });

  it('keeps Create enabled when model listing fails', async () => {
    fetchMock.mockImplementation((path: string, init?: RequestInit) => {
      if (path.includes('/models')) return jsonResponse({ error: 'boom' }, 500);
      return defaultFetchMock(path, init);
    });
    await goToTeamStep();
    expect(
      await screen.findByText("Couldn't get Claude Code's models. Using Claude Code's default for now."),
    ).toBeInTheDocument();
    expect(screen.getByRole('button', { name: INIT_COPY.create })).toBeEnabled();
  });

  it('does not enable a CLI until the team step', async () => {
    renderWizard();
    fireEvent.click(await screen.findByRole('button', { name: INIT_COPY.browse }));
    const next = screen.getByRole('button', { name: INIT_COPY.next });
    await waitFor(() => expect(next).toBeEnabled());
    fireEvent.click(next);
    expect(
      fetchMockCalls().filter(
        (call) =>
          String(call[0]).match(/\/api\/tools\/connectors\/[^/]+$/) &&
          call[1]?.method === 'PATCH',
      ),
    ).toHaveLength(0);
    fireEvent.click(screen.getByRole('button', { name: INIT_COPY.next }));
    await waitFor(() =>
      expect(
        fetchMockCalls().some(
          (call) =>
            call[0] === '/api/tools/connectors/claude-code' && call[1]?.method === 'PATCH',
        ),
      ).toBe(true),
    );
  });
});

function connectorItem(overrides: {
  id: string;
  displayName: string;
  readiness?: string | null;
}) {
  return {
    id: overrides.id,
    displayName: overrides.displayName,
    console: 'structured',
    caps: { readOnlyTools: false, chatResume: false },
    readiness: overrides.readiness ?? null,
    enabled: true,
  };
}

function toolConnectorStatus(overrides: {
  id: string;
  displayName: string;
  readiness: string;
  found: boolean;
}) {
  return {
    id: overrides.id,
    displayName: overrides.displayName,
    enabled: true,
    cli: {
      found: overrides.found,
      path: overrides.found ? `/usr/bin/${overrides.id}` : null,
      probe: {
        status: overrides.found ? 'ok' : 'not_run',
        detail: overrides.found ? `${overrides.id} 1.0` : null,
      },
    },
    auth: {
      status: overrides.readiness === 'ready' ? 'detected' : 'not_found',
      envSet: [],
      pathsFound: [],
    },
    authHint: '',
    docsUrl: '',
    lastRun: null,
    lastCheck: null,
    probedAt: '2026-10-03T10:00:00Z',
    readiness: overrides.readiness,
  };
}

async function goToTeamStep() {
  const result = renderWizard();
  fireEvent.click(await screen.findByRole('button', { name: INIT_COPY.browse }));
  const next = screen.getByRole('button', { name: INIT_COPY.next });
  await waitFor(() => expect(next).toBeEnabled());
  fireEvent.click(next);
  fireEvent.click(screen.getByRole('button', { name: INIT_COPY.next }));
  return result;
}

function postCount() {
  return fetchMockCalls().filter((call) => call[0] === '/api/init' && call[1]?.method === 'POST')
    .length;
}

function postCall() {
  return fetchMockCalls().find((call) => call[0] === '/api/init' && call[1]?.method === 'POST');
}

function fetchMockCalls(): [string, RequestInit?][] {
  return (globalThis.fetch as ReturnType<typeof vi.fn>).mock.calls as [string, RequestInit?][];
}

function session(desktopMode: boolean, role = 'admin'): SessionContextValue {
  return {
    user: { id: '1', email: 'admin@localhost', role },
    loading: false,
    desktopMode,
    establishSession: () => {},
    logout: () => Promise.resolve(),
  };
}

function renderOffer(desktopMode: boolean, role = 'admin') {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <ToastProvider>
        <SessionContext.Provider value={session(desktopMode, role)}>
          <ThemeProvider>
            <MemoryRouter>
              <InitWizardOffer />
            </MemoryRouter>
          </ThemeProvider>
        </SessionContext.Provider>
      </ToastProvider>
    </QueryClientProvider>,
  );
  return client;
}

function deferredJson(body: unknown, status = 200) {
  let resolve!: (value: Response) => void;
  const promise = new Promise<Response>((r) => {
    resolve = r;
  });
  return {
    promise,
    resolve: () =>
      resolve(
        new Response(JSON.stringify(body), {
          status,
          headers: { 'Content-Type': 'application/json' },
        }),
      ),
  };
}

describe('InitWizardOffer', () => {
  const fetchMock = vi.fn();

  beforeEach(() => {
    localStorage.clear();
    fetchMock.mockReset();
    fetchMock.mockImplementation((path: string, init?: RequestInit) => {
      if (path === '/api/boards') return jsonResponse([]);
      if (path === '/api/repos') return jsonResponse([]);
      if (path === '/api/agents') {
        return jsonResponse({
          items: [{ id: 'a1', name: 'PM', role: 'PM', presetSource: 'pm' }],
        });
      }
      return defaultFetchMock(path, init);
    });
    vi.stubGlobal('fetch', fetchMock);
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('opens as a welcome page on an empty desktop workspace even when agents exist', async () => {
    renderOffer(true);
    expect(await screen.findByTestId('init-intro')).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: INIT_COPY.introSlide1Title })).toBeInTheDocument();
    expect(screen.getByTestId('init-offer')).toHaveAttribute('data-open', 'yes');
    expect(screen.getByTestId('init-offer')).toHaveAttribute('data-settled', 'yes');
    expect(screen.getByTestId('init-welcome')).toBeInTheDocument();
    expect(screen.queryByTestId('init-cover')).not.toBeInTheDocument();
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(screen.queryByTestId('init-wizard-card')).not.toBeInTheDocument();
  });

  it('Skip intro lands on the repository step without setting the flag', async () => {
    renderOffer(true);
    fireEvent.click(await screen.findByRole('button', { name: INIT_COPY.skipIntro }));
    expect(await screen.findByTestId('init-wizard-card')).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: INIT_COPY.repository })).toBeInTheDocument();
    expect(localStorage.getItem('coppice.initWizard')).toBeNull();
  });

  it('shows a cover while checks load so the home page never flashes first', async () => {
    const boards = deferredJson([]);
    const repos = deferredJson([]);
    fetchMock.mockImplementation((path: string, init?: RequestInit) => {
      if (path === '/api/boards') return boards.promise;
      if (path === '/api/repos') return repos.promise;
      return defaultFetchMock(path, init);
    });
    renderOffer(true);
    expect(screen.getByTestId('init-cover')).toBeInTheDocument();
    expect(screen.queryByTestId('init-welcome')).not.toBeInTheDocument();
    expect(screen.getByTestId('init-offer')).toHaveAttribute('data-settled', 'no');
    expect(screen.getByTestId('init-offer')).toHaveAttribute('data-open', 'no');

    boards.resolve();
    repos.resolve();
    expect(await screen.findByTestId('init-welcome')).toBeInTheDocument();
    expect(screen.queryByTestId('init-cover')).not.toBeInTheDocument();
    expect(screen.getByTestId('init-offer')).toHaveAttribute('data-settled', 'yes');
    expect(screen.getByTestId('init-offer')).toHaveAttribute('data-open', 'yes');
  });

  it('leaves the welcome page when setup is skipped after the intro', async () => {
    renderOffer(true);
    fireEvent.click(await screen.findByRole('button', { name: INIT_COPY.skipIntro }));
    const card = await screen.findByTestId('init-wizard-card');
    fireEvent.click(within(card).getByRole('button', { name: INIT_COPY.skip }));
    await waitFor(() => expect(screen.queryByTestId('init-welcome')).not.toBeInTheDocument());
    expect(localStorage.getItem('coppice.initWizard')).toBe('skipped');
  });

  it('stays closed when a repo already exists', async () => {
    fetchMock.mockImplementation((path: string) => {
      if (path === '/api/boards') return jsonResponse([]);
      if (path === '/api/repos') return jsonResponse([{ id: 'repo-1' }]);
      return jsonResponse([]);
    });
    renderOffer(true);
    await waitFor(() =>
      expect(screen.getByTestId('init-offer')).toHaveAttribute('data-settled', 'yes'),
    );
    expect(screen.getByTestId('init-offer')).toHaveAttribute('data-open', 'no');
    expect(screen.queryByTestId('init-cover')).not.toBeInTheDocument();
    expect(screen.queryByTestId('init-welcome')).not.toBeInTheDocument();
  });

  it('stays closed when a board already exists', async () => {
    fetchMock.mockImplementation((path: string) => {
      if (path === '/api/boards') return jsonResponse([{ id: 'board-1', name: 'Main' }]);
      if (path === '/api/repos') return jsonResponse([]);
      return jsonResponse([]);
    });
    renderOffer(true);
    await waitFor(() =>
      expect(screen.getByTestId('init-offer')).toHaveAttribute('data-settled', 'yes'),
    );
    expect(screen.getByTestId('init-offer')).toHaveAttribute('data-open', 'no');
    expect(screen.queryByTestId('init-cover')).not.toBeInTheDocument();
    expect(screen.queryByTestId('init-welcome')).not.toBeInTheDocument();
  });

  it('clears the cover when a check errors so it never stays stuck', async () => {
    fetchMock.mockImplementation((path: string) => {
      if (path === '/api/boards') return jsonResponse([]);
      if (path === '/api/repos') return jsonResponse({ error: 'boom' }, 500);
      return jsonResponse([]);
    });
    renderOffer(true);
    await waitFor(() =>
      expect(screen.getByTestId('init-offer')).toHaveAttribute('data-settled', 'yes'),
    );
    expect(screen.getByTestId('init-offer')).toHaveAttribute('data-open', 'no');
    expect(screen.queryByTestId('init-cover')).not.toBeInTheDocument();
    expect(screen.queryByTestId('init-welcome')).not.toBeInTheDocument();
  });

  it('stays closed outside the desktop app', () => {
    renderOffer(false);
    expect(screen.queryByRole('heading', { name: INIT_COPY.welcomeTitle })).not.toBeInTheDocument();
    expect(screen.queryByTestId('init-offer')).not.toBeInTheDocument();
    expect(screen.queryByTestId('init-cover')).not.toBeInTheDocument();
  });
});
