import '@testing-library/jest-dom/vitest';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MemoryRouter, Route, Routes } from 'react-router-dom';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { ApiError } from '../../lib/api';
import { ChatPage } from './ChatPage';

const mocks = vi.hoisted(() => ({
  createSession: vi.fn(),
  postMessage: vi.fn(),
  postMessagePending: false,
  stopSession: vi.fn(),
  stopSessionPending: false,
  uploadAttachment: vi.fn(),
  acceptProposal: vi.fn(),
  rejectProposal: vi.fn(),
  openTicket: vi.fn(),
  refetchMessages: vi.fn(),
  onLiveFinished: null as (() => void) | null,
  sessions: [] as Array<{
    id: string;
    boardId: string | null;
    ownerUserId: string;
    agentId: string;
    repoId: string | null;
    status: 'active' | 'archived' | 'cutoff';
    lastMessagePreview?: string;
    lastMessageRole?: 'human' | 'agent' | 'system';
    hasActiveRun?: boolean;
    activeRunId?: string | null;
    title?: string | null;
    createdAt: string;
    updatedAt: string;
  }>,
  olderBeforeSeq: null as number | null,
  fetchOlderMessages: vi.fn(),
  messages: [] as Array<{
    id: string;
    sessionId: string;
    seq: number;
    role: 'human' | 'agent' | 'system';
    body: string;
    agentRunId: string | null;
    actionMetadata: unknown;
    attachmentIds: string[];
    attachments: Array<{
      id: string;
      filename: string;
      contentType: string;
      sizeBytes: number;
    }>;
    createdAt: string;
  }>,
}));

vi.mock('../agents/useAgents', () => ({
  useAgents: () => ({
    data: [
      {
        id: '00000000-0000-4000-8000-000000000010',
        name: 'Backend Engineer',
        role: 'Engineer',
        enabled: true,
        connector: 'claude-code',
      },
      {
        id: '00000000-0000-4000-8000-000000000011',
        name: 'Disabled Agent',
        role: 'Engineer',
        enabled: false,
        connector: 'claude-code',
      },
      {
        id: '00000000-0000-4000-8000-000000000012',
        name: 'Kilo Agent',
        role: 'Assistant',
        enabled: true,
        connector: 'kilo-code',
      },
      {
        id: '00000000-0000-4000-8000-000000000013',
        name: 'Codex Agent',
        role: 'Engineer',
        enabled: true,
        connector: 'codex',
      },
      {
        id: '00000000-0000-4000-8000-000000000014',
        name: 'OpenCode Agent',
        role: 'Engineer',
        enabled: true,
        connector: 'opencode',
      },
      {
        id: '00000000-0000-4000-8000-000000000015',
        name: 'Cursor Agent',
        role: 'Assistant',
        enabled: true,
        connector: 'cursor',
      },
      {
        id: '00000000-0000-4000-8000-000000000016',
        name: 'Unknown CLI',
        role: 'Engineer',
        enabled: true,
        connector: 'not-a-connector',
      },
    ],
  }),
}));

vi.mock('../boards/useBoards', () => ({
  useBoards: () => ({
    data: [
      {
        id: '00000000-0000-4000-8000-000000000003',
        name: 'Coppice',
        slug: 'coppice',
        createdAt: '2026-09-08T00:00:00Z',
      },
    ],
  }),
}));

vi.mock('../tickets/useOpenTicket', () => ({
  useOpenTicket: () => mocks.openTicket,
}));

vi.mock('../tickets/useTicket', () => ({
  useUploadAttachment: () => ({
    mutateAsync: mocks.uploadAttachment,
    isPending: false,
  }),
}));

vi.mock('./useChat', () => ({
  CHAT_SESSIONS_QUERY_KEY: ['chat-sessions'],
  useChatSessions: () => ({
    data: mocks.sessions,
    isLoading: false,
  }),
  useChatSession: (sessionId: string | null) => ({
    data: mocks.sessions.find((session) => session.id === sessionId),
  }),
  useChatMessages: () => ({
    data: { messages: mocks.messages, olderBeforeSeq: mocks.olderBeforeSeq ?? undefined },
    refetch: mocks.refetchMessages,
  }),
  fetchOlderMessages: (...args: unknown[]) => mocks.fetchOlderMessages(...args),
  useCreateChatSession: () => ({
    mutateAsync: mocks.createSession,
    isPending: false,
  }),
  usePostChatMessage: () => ({
    mutateAsync: mocks.postMessage,
    isPending: mocks.postMessagePending,
  }),
  useStopChatSession: () => ({
    mutateAsync: mocks.stopSession,
    isPending: mocks.stopSessionPending,
  }),
  useAcceptChatProposal: () => ({
    mutateAsync: mocks.acceptProposal,
    isPending: false,
  }),
  useRejectChatProposal: () => ({
    mutateAsync: mocks.rejectProposal,
    isPending: false,
  }),
}));

vi.mock('./useChatRunLiveStream', () => ({
  useChatRunLiveStream: (
    runId: string | null,
    opts?: { onFinished?: () => void },
  ) => {
    mocks.onLiveFinished = opts?.onFinished ?? null;
    return {
      text: runId ? 'Partial…' : '',
      thinkingText: '',
      replyText: runId ? 'Partial…' : '',
      connection: 'open' as const,
      error: null,
      finished: false,
      store: null,
      consoleEntries: [],
      awaiting: false,
      thinkingLabel: 'Thinking…',
      hasOpenCode: false,
      hasConsole: false,
    };
  },
}));

function renderChat(path = '/chat') {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={[path]}>
        <Routes>
          <Route path="/chat" element={<ChatPage />} />
          <Route path="/chat/new/:agentId" element={<ChatPage />} />
          <Route path="/chat/:sessionId" element={<ChatPage />} />
          <Route path="/knowledge" element={<div>Knowledge inbox</div>} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

const ACTIVE_SESSION = {
  id: '00000000-0000-4000-8000-000000000001',
  boardId: '00000000-0000-4000-8000-000000000003',
  ownerUserId: '00000000-0000-4000-8000-000000000002',
  agentId: '00000000-0000-4000-8000-000000000010',
  repoId: null,
  status: 'active' as const,
  lastMessagePreview: 'Prior message',
  hasActiveRun: false,
  createdAt: '2026-09-08T00:00:00Z',
  updatedAt: '2026-09-08T00:00:00Z',
};

describe('ChatPage', () => {
  beforeEach(() => {
    mocks.olderBeforeSeq = null;
    mocks.fetchOlderMessages.mockReset();
    mocks.createSession.mockReset();
    mocks.postMessage.mockReset();
    mocks.postMessagePending = false;
    mocks.stopSession.mockReset();
    mocks.stopSessionPending = false;
    mocks.uploadAttachment.mockReset();
    mocks.acceptProposal.mockReset();
    mocks.rejectProposal.mockReset();
    mocks.openTicket.mockReset();
    mocks.refetchMessages.mockReset();
    mocks.onLiveFinished = null;
    mocks.sessions = [];
    mocks.messages = [];
    vi.stubGlobal(
      'URL',
      class extends URL {
        static createObjectURL = vi.fn(() => 'blob:mock-preview');
        static revokeObjectURL = vi.fn();
      },
    );
  });

  it('opens an empty chat and creates the session on the first message', async () => {
    mocks.createSession.mockResolvedValue({
      id: '00000000-0000-4000-8000-000000000001',
      boardId: null,
      ownerUserId: '00000000-0000-4000-8000-000000000002',
      agentId: '00000000-0000-4000-8000-000000000014',
      repoId: null,
      status: 'active',
      createdAt: '2026-09-08T00:00:00Z',
      updatedAt: '2026-09-08T00:00:00Z',
    });
    mocks.postMessage.mockResolvedValue({
      message: {
        id: '00000000-0000-4000-8000-000000000031',
        sessionId: '00000000-0000-4000-8000-000000000001',
        seq: 1,
        role: 'human',
        body: 'Hello',
        agentRunId: '00000000-0000-4000-8000-000000000040',
        actionMetadata: null,
        attachmentIds: [],
        attachments: [],
        createdAt: '2026-09-08T00:02:00Z',
      },
      runId: '00000000-0000-4000-8000-000000000040',
    });

    renderChat('/chat');
    fireEvent.click(screen.getByRole('link', { name: /OpenCode Agent/ }));

    expect(screen.getByTestId('chat-composer')).toBeInTheDocument();
    expect(screen.queryByText(/run commands on your computer/)).not.toBeInTheDocument();
    expect(mocks.createSession).not.toHaveBeenCalled();

    fireEvent.change(screen.getByLabelText('Message'), {
      target: { value: 'Hello' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Send' }));

    await waitFor(() => {
      expect(mocks.createSession).toHaveBeenCalledWith({
        agentId: '00000000-0000-4000-8000-000000000014',
      });
      expect(mocks.postMessage).toHaveBeenCalledWith({
        body: 'Hello',
        sessionId: '00000000-0000-4000-8000-000000000001',
      });
    });
  });

  it('swaps Send for Stop while a reply is pending and stops on click', async () => {
    const runId = '00000000-0000-4000-8000-000000000040';
    mocks.sessions = [
      {
        ...ACTIVE_SESSION,
        hasActiveRun: true,
        activeRunId: runId,
      },
    ];
    mocks.messages = [
      {
        id: '00000000-0000-4000-8000-000000000030',
        sessionId: ACTIVE_SESSION.id,
        seq: 1,
        role: 'human',
        body: 'Go',
        agentRunId: runId,
        actionMetadata: null,
        attachmentIds: [],
        attachments: [],
        createdAt: '2026-09-08T00:01:00Z',
      },
    ];
    mocks.stopSession.mockResolvedValue({
      ...ACTIVE_SESSION,
      hasActiveRun: false,
      activeRunId: null,
    });

    renderChat(`/chat/${ACTIVE_SESSION.id}`);

    expect(screen.queryByTestId('chat-composer-send')).not.toBeInTheDocument();
    const stop = await screen.findByTestId('chat-composer-stop');
    expect(stop).toHaveTextContent('Stop');
    expect(screen.getByLabelText('Message')).toBeDisabled();
    expect(screen.getByLabelText('Message')).toHaveAttribute(
      'aria-describedby',
      'chat-composer-hint',
    );
    expect(screen.getByText(/Esc to stop/)).toBeInTheDocument();

    fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => {
      expect(mocks.stopSession).toHaveBeenCalledTimes(1);
    });

    fireEvent.click(stop);
    await waitFor(() => {
      expect(mocks.stopSession).toHaveBeenCalled();
    });
  });

  it('refetches chat designs when a live turn finishes', async () => {
    const runId = '00000000-0000-4000-8000-000000000040';
    mocks.sessions = [
      {
        ...ACTIVE_SESSION,
        hasActiveRun: true,
        activeRunId: runId,
      },
    ];
    mocks.messages = [
      {
        id: '00000000-0000-4000-8000-000000000030',
        sessionId: ACTIVE_SESSION.id,
        seq: 1,
        role: 'human',
        body: 'Go',
        agentRunId: runId,
        actionMetadata: null,
        attachmentIds: [],
        attachments: [],
        createdAt: '2026-09-08T00:01:00Z',
      },
    ];
    const invalidateSpy = vi.spyOn(QueryClient.prototype, 'invalidateQueries');
    renderChat(`/chat/${ACTIVE_SESSION.id}`);
    expect(mocks.onLiveFinished).toEqual(expect.any(Function));
    act(() => {
      mocks.onLiveFinished!();
    });
    await waitFor(() => {
      expect(mocks.refetchMessages).toHaveBeenCalled();
      expect(invalidateSpy).toHaveBeenCalledWith({
        queryKey: ['designs', 'chat', ACTIVE_SESSION.id],
      });
    });
    invalidateSpy.mockRestore();
  });

  it('has no Chat heading and starts the composer at one line', () => {
    mocks.sessions = [ACTIVE_SESSION];
    renderChat(`/chat/${ACTIVE_SESSION.id}`);

    expect(screen.queryByRole('heading', { level: 1, name: 'Chat' })).not.toBeInTheDocument();
    const input = screen.getByLabelText('Message');
    expect(input).toHaveAttribute('rows', '1');
    expect(input).toHaveAttribute(
      'placeholder',
      'Message the agent… Enter to send · Shift+Enter for a new line · up to 5 files',
    );
    expect(input).not.toHaveAttribute('aria-describedby');
    expect(input.className).toContain('max-h-36');
    expect(input.className).toContain('min-h-[2.75rem]');
    expect(input.className).not.toContain('min-h-[80px]');
    expect(screen.queryByText(/Enter to send/)).not.toBeInTheDocument();

    const header = screen.getByTestId('chat-session-header');
    expect(within(header).getByRole('heading', { name: 'Backend Engineer' })).toHaveAttribute(
      'title',
      'Backend Engineer',
    );
    expect(within(header).getByText('Engineer')).toBeInTheDocument();
  });

  it('grows the composer with the draft up to the measured height', () => {
    mocks.sessions = [ACTIVE_SESSION];
    renderChat(`/chat/${ACTIVE_SESSION.id}`);
    const input = screen.getByLabelText('Message') as HTMLTextAreaElement;
    Object.defineProperty(input, 'scrollHeight', { configurable: true, get: () => 120 });
    fireEvent.change(input, { target: { value: 'line one\nline two\nline three' } });
    expect(input.style.height).toBe('120px');
  });

  it('shows the full unavailable sentence when chat is off', () => {
    renderChat('/chat/new/00000000-0000-4000-8000-000000000016');
    const status = screen.getByRole('status');
    expect(status).toHaveTextContent(
      "Chat isn't available for not-a-connector yet, because Coppice can't keep it read-only.",
    );
    expect(status.className).toContain('text-xs');
    expect(screen.queryByTestId('chat-composer')).not.toBeInTheDocument();
    expect(screen.queryByText(/run commands on your computer/)).not.toBeInTheDocument();
  });

  it('shows no read-only warning for Claude Code or Kilo Code', () => {
    mocks.sessions = [{ ...ACTIVE_SESSION, agentId: '00000000-0000-4000-8000-000000000010' }];
    const { unmount } = renderChat(`/chat/${ACTIVE_SESSION.id}`);
    expect(screen.queryByText(/run commands on your computer/)).not.toBeInTheDocument();
    expect(screen.getByTestId('chat-composer')).toBeInTheDocument();
    unmount();

    mocks.sessions = [{ ...ACTIVE_SESSION, agentId: '00000000-0000-4000-8000-000000000012' }];
    renderChat(`/chat/${ACTIVE_SESSION.id}`);
    expect(screen.queryByText(/run commands on your computer/)).not.toBeInTheDocument();
    expect(screen.getByTestId('chat-composer')).toBeInTheDocument();
  });

  it('loads earlier messages above the newest page', async () => {
    Object.defineProperty(HTMLElement.prototype, 'offsetHeight', {
      configurable: true,
      get() {
        return 480;
      },
    });
    Object.defineProperty(HTMLElement.prototype, 'offsetWidth', {
      configurable: true,
      get() {
        return 640;
      },
    });
    const message = (seq: number, body: string) => ({
      id: `00000000-0000-4000-8000-${String(100 + seq).padStart(12, '0')}`,
      sessionId: '00000000-0000-4000-8000-000000000001',
      seq,
      role: 'human' as const,
      body,
      agentRunId: null,
      actionMetadata: null,
      attachmentIds: [],
      attachments: [],
      createdAt: '2026-09-08T00:01:00Z',
    });
    mocks.sessions = [ACTIVE_SESSION];
    mocks.messages = [message(100, 'Newest page message')];
    mocks.olderBeforeSeq = 100;
    mocks.fetchOlderMessages.mockResolvedValue({ messages: [message(99, 'An earlier message')] });
    renderChat('/chat/00000000-0000-4000-8000-000000000001');

    fireEvent.click(await screen.findByRole('button', { name: 'Load earlier messages' }));
    expect(await screen.findByText('An earlier message')).toBeInTheDocument();
    expect(mocks.fetchOlderMessages).toHaveBeenCalledWith('00000000-0000-4000-8000-000000000001', 100);
    expect(screen.queryByRole('button', { name: 'Load earlier messages' })).not.toBeInTheDocument();
  });

  it('lists sessions and sends a message that starts a live turn', async () => {
    Object.defineProperty(HTMLElement.prototype, 'offsetHeight', {
      configurable: true,
      get() {
        return 480;
      },
    });
    Object.defineProperty(HTMLElement.prototype, 'offsetWidth', {
      configurable: true,
      get() {
        return 640;
      },
    });

    mocks.sessions = [ACTIVE_SESSION];
    mocks.messages = [
      {
        id: '00000000-0000-4000-8000-000000000030',
        sessionId: '00000000-0000-4000-8000-000000000001',
        seq: 1,
        role: 'human',
        body: 'Prior message',
        agentRunId: null,
        actionMetadata: null,
        attachmentIds: [],
        attachments: [],
        createdAt: '2026-09-08T00:01:00Z',
      },
    ];
    mocks.postMessage.mockResolvedValue({
      message: {
        id: '00000000-0000-4000-8000-000000000031',
        sessionId: '00000000-0000-4000-8000-000000000001',
        seq: 2,
        role: 'human',
        body: 'What is cwd?',
        agentRunId: '00000000-0000-4000-8000-000000000040',
        actionMetadata: null,
        attachmentIds: [],
        attachments: [],
        createdAt: '2026-09-08T00:02:00Z',
      },
      runId: '00000000-0000-4000-8000-000000000040',
    });

    renderChat('/chat/00000000-0000-4000-8000-000000000001');

    const transcript = await screen.findByTestId('chat-message-list');
    expect(within(transcript).getByText('Prior message')).toBeInTheDocument();
    expect(screen.getByTestId('chat-session-pane')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Create ticket' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Propose knowledge' })).not.toBeInTheDocument();
    expect(screen.getByTestId('chat-composer')).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText('Message'), {
      target: { value: 'What is cwd?' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Send' }));

    await waitFor(() => {
      expect(mocks.postMessage).toHaveBeenCalledWith({
        body: 'What is cwd?',
      });
    });
    expect(await screen.findByTestId('chat-streaming-bubble')).toBeInTheDocument();
    expect(screen.queryByTestId('chat-live-turn')).toBeNull();
    expect(screen.getByText(/Partial/)).toBeInTheDocument();
  });

  it('uploads attachments then posts message with attachmentIds', async () => {
    Object.defineProperty(HTMLElement.prototype, 'offsetHeight', {
      configurable: true,
      get() {
        return 480;
      },
    });
    Object.defineProperty(HTMLElement.prototype, 'offsetWidth', {
      configurable: true,
      get() {
        return 640;
      },
    });

    const attachmentId = '00000000-0000-4000-8000-000000000090';
    mocks.sessions = [ACTIVE_SESSION];
    mocks.uploadAttachment.mockResolvedValue({
      id: attachmentId,
      filename: 'shot.png',
      contentType: 'image/png',
      sizeBytes: 1024,
    });
    mocks.postMessage.mockResolvedValue({
      message: {
        id: '00000000-0000-4000-8000-000000000031',
        sessionId: ACTIVE_SESSION.id,
        seq: 1,
        role: 'human',
        body: 'Look at this',
        agentRunId: '00000000-0000-4000-8000-000000000040',
        actionMetadata: null,
        attachmentIds: [attachmentId],
        attachments: [
          {
            id: attachmentId,
            filename: 'shot.png',
            contentType: 'image/png',
            sizeBytes: 1024,
          },
        ],
        createdAt: '2026-09-08T00:02:00Z',
      },
      runId: '00000000-0000-4000-8000-000000000040',
    });

    renderChat(`/chat/${ACTIVE_SESSION.id}`);

    const file = new File(['png-bytes'], 'shot.png', { type: 'image/png' });
    fireEvent.change(screen.getByTestId('chat-composer-files'), {
      target: { files: [file] },
    });
    expect(await screen.findByAltText('shot.png')).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText('Message'), {
      target: { value: 'Look at this' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Send' }));

    await waitFor(() => {
      expect(mocks.uploadAttachment).toHaveBeenCalledWith(file);
      expect(mocks.postMessage).toHaveBeenCalledWith({
        body: 'Look at this',
        attachmentIds: [attachmentId],
      });
    });
  });

  it('sends attachment-only messages', async () => {
    Object.defineProperty(HTMLElement.prototype, 'offsetHeight', {
      configurable: true,
      get() {
        return 480;
      },
    });
    Object.defineProperty(HTMLElement.prototype, 'offsetWidth', {
      configurable: true,
      get() {
        return 640;
      },
    });

    const attachmentId = '00000000-0000-4000-8000-000000000091';
    mocks.sessions = [ACTIVE_SESSION];
    mocks.uploadAttachment.mockResolvedValue({
      id: attachmentId,
      filename: 'notes.txt',
      contentType: 'text/plain',
      sizeBytes: 12,
    });
    mocks.postMessage.mockResolvedValue({
      message: {
        id: '00000000-0000-4000-8000-000000000032',
        sessionId: ACTIVE_SESSION.id,
        seq: 1,
        role: 'human',
        body: '',
        agentRunId: '00000000-0000-4000-8000-000000000041',
        actionMetadata: null,
        attachmentIds: [attachmentId],
        attachments: [
          {
            id: attachmentId,
            filename: 'notes.txt',
            contentType: 'text/plain',
            sizeBytes: 12,
          },
        ],
        createdAt: '2026-09-08T00:02:00Z',
      },
      runId: '00000000-0000-4000-8000-000000000041',
    });

    renderChat(`/chat/${ACTIVE_SESSION.id}`);

    const file = new File(['hello notes'], 'notes.txt', { type: 'text/plain' });
    fireEvent.change(screen.getByTestId('chat-composer-files'), {
      target: { files: [file] },
    });
    expect(await screen.findByText('notes.txt')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Send' }));

    await waitFor(() => {
      expect(mocks.postMessage).toHaveBeenCalledWith({
        body: '',
        attachmentIds: [attachmentId],
      });
    });
  });

  it('surfaces upload errors in the composer', async () => {
    mocks.sessions = [ACTIVE_SESSION];
    mocks.uploadAttachment.mockRejectedValue(
      new ApiError(413, JSON.stringify({ message: 'File too large' })),
    );

    renderChat(`/chat/${ACTIVE_SESSION.id}`);

    const big = new File(['x'], 'big.png', { type: 'image/png' });
    fireEvent.change(screen.getByTestId('chat-composer-files'), {
      target: { files: [big] },
    });
    expect(await screen.findByAltText('big.png')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Send' }));

    expect(await screen.findByRole('alert')).toHaveTextContent('File too large');
  });

  it('shows a pending ticket proposal under the agent reply and creates it on click', async () => {
    mocks.sessions = [ACTIVE_SESSION];
    mocks.messages = [
      {
        id: '00000000-0000-4000-8000-000000000070',
        sessionId: ACTIVE_SESSION.id,
        seq: 2,
        role: 'agent',
        body: 'Draft ready for you to confirm.',
        agentRunId: '00000000-0000-4000-8000-000000000040',
        actionMetadata: {
          proposals: [
            {
              id: '00000000-0000-4000-8000-000000000071',
              type: 'create_ticket',
              status: 'pending',
              title: 'Harden chat cwd resolution',
              description: '## Context\n\nUnbound chat sessions need a safe cwd.',
            },
          ],
        },
        attachmentIds: [],
        attachments: [],
        createdAt: '2026-09-08T00:02:00Z',
      },
    ];
    mocks.acceptProposal.mockResolvedValue({
      message: mocks.messages[0],
      ticket: {
        id: '00000000-0000-4000-8000-000000000050',
        boardId: ACTIVE_SESSION.boardId,
        title: 'Harden chat cwd resolution',
        status: 'backlog',
      },
    });

    renderChat(`/chat/${ACTIVE_SESSION.id}`);

    const card = screen.getByTestId('chat-proposal-card');
    expect(card).toHaveAttribute('data-status', 'pending');
    expect(within(card).getByText('Harden chat cwd resolution')).toBeInTheDocument();
    expect(within(card).queryByRole('combobox', { name: 'Board' })).not.toBeInTheDocument();

    fireEvent.click(within(card).getByRole('button', { name: 'Create ticket' }));

    await waitFor(() => {
      expect(mocks.acceptProposal).toHaveBeenCalledWith({
        messageId: '00000000-0000-4000-8000-000000000070',
        proposalId: '00000000-0000-4000-8000-000000000071',
        title: 'Harden chat cwd resolution',
        description: '## Context\n\nUnbound chat sessions need a safe cwd.',
        boardId: ACTIVE_SESSION.boardId,
      });
    });
    expect(mocks.openTicket).not.toHaveBeenCalled();
  });

  it('lets the human untick a child and updates Create N tickets', async () => {
    mocks.sessions = [ACTIVE_SESSION];
    mocks.messages = [
      {
        id: '00000000-0000-4000-8000-000000000070',
        sessionId: ACTIVE_SESSION.id,
        seq: 2,
        role: 'agent',
        body: 'Draft ready.',
        agentRunId: '00000000-0000-4000-8000-000000000040',
        actionMetadata: {
          proposals: [
            {
              id: '00000000-0000-4000-8000-000000000071',
              type: 'create_ticket',
              status: 'pending',
              title: 'Parent epic',
              description: 'Parent body',
              children: [
                {
                  id: '00000000-0000-4000-8000-000000000072',
                  title: 'Child A',
                  description: 'A',
                },
                {
                  id: '00000000-0000-4000-8000-000000000073',
                  title: 'Child B',
                  description: 'B',
                },
              ],
            },
          ],
        },
        attachmentIds: [],
        attachments: [],
        createdAt: '2026-09-08T00:02:00Z',
      },
    ];
    mocks.acceptProposal.mockResolvedValue({
      message: mocks.messages[0],
      ticket: {
        id: '00000000-0000-4000-8000-000000000050',
        boardId: ACTIVE_SESSION.boardId,
        title: 'Parent epic',
        status: 'backlog',
      },
      children: [
        {
          id: '00000000-0000-4000-8000-000000000051',
          boardId: ACTIVE_SESSION.boardId,
          title: 'Child A',
          status: 'backlog',
        },
      ],
    });

    renderChat(`/chat/${ACTIVE_SESSION.id}`);

    const card = screen.getByTestId('chat-proposal-card');
    expect(within(card).getByText('Child tickets (2 of 2)')).toBeInTheDocument();
    expect(
      within(card).getByRole('button', { name: 'Create 3 tickets' }),
    ).toBeInTheDocument();

    fireEvent.click(within(card).getByRole('checkbox', { name: 'Child B' }));
    expect(within(card).getByText('Child tickets (1 of 2)')).toBeInTheDocument();
    expect(
      within(card).getByRole('button', { name: 'Create 2 tickets' }),
    ).toBeInTheDocument();

    fireEvent.click(within(card).getByRole('button', { name: 'Create 2 tickets' }));

    await waitFor(() => {
      expect(mocks.acceptProposal).toHaveBeenCalledWith({
        messageId: '00000000-0000-4000-8000-000000000070',
        proposalId: '00000000-0000-4000-8000-000000000071',
        title: 'Parent epic',
        description: 'Parent body',
        boardId: ACTIVE_SESSION.boardId,
        selectedChildIds: ['00000000-0000-4000-8000-000000000072'],
      });
    });
  });

  it('rejects a proposal from the chat card without creating anything', async () => {
    mocks.sessions = [ACTIVE_SESSION];
    mocks.messages = [
      {
        id: '00000000-0000-4000-8000-000000000080',
        sessionId: ACTIVE_SESSION.id,
        seq: 2,
        role: 'agent',
        body: 'Want a ticket?',
        agentRunId: '00000000-0000-4000-8000-000000000040',
        actionMetadata: {
          proposals: [
            {
              id: '00000000-0000-4000-8000-000000000081',
              type: 'create_ticket',
              status: 'pending',
              title: 'Not wanted',
            },
          ],
        },
        attachmentIds: [],
        attachments: [],
        createdAt: '2026-09-08T00:02:00Z',
      },
    ];
    mocks.rejectProposal.mockResolvedValue({ ...mocks.messages[0] });

    renderChat(`/chat/${ACTIVE_SESSION.id}`);

    fireEvent.click(
      within(screen.getByTestId('chat-proposal-card')).getByRole('button', { name: 'Reject' }),
    );

    await waitFor(() => {
      expect(mocks.rejectProposal).toHaveBeenCalledWith({
        messageId: '00000000-0000-4000-8000-000000000080',
        proposalId: '00000000-0000-4000-8000-000000000081',
      });
    });
    expect(mocks.acceptProposal).not.toHaveBeenCalled();
  });

  it('submits on Enter with a non-empty body', async () => {
    mocks.sessions = [ACTIVE_SESSION];
    mocks.postMessage.mockResolvedValue({
      message: {
        id: '00000000-0000-4000-8000-000000000031',
        sessionId: ACTIVE_SESSION.id,
        seq: 2,
        role: 'human',
        body: 'Hello via Enter',
        agentRunId: '00000000-0000-4000-8000-000000000040',
        actionMetadata: null,
        attachmentIds: [],
        attachments: [],
        createdAt: '2026-09-08T00:02:00Z',
      },
      runId: '00000000-0000-4000-8000-000000000040',
    });

    renderChat(`/chat/${ACTIVE_SESSION.id}`);

    const input = await screen.findByLabelText('Message');
    fireEvent.change(input, { target: { value: 'Hello via Enter' } });
    fireEvent.keyDown(input, { key: 'Enter', code: 'Enter' });

    await waitFor(() => {
      expect(mocks.postMessage).toHaveBeenCalledWith({
        body: 'Hello via Enter',
      });
    });
  });

  it('inserts a newline on Shift+Enter without submitting', async () => {
    mocks.sessions = [ACTIVE_SESSION];

    renderChat(`/chat/${ACTIVE_SESSION.id}`);

    const input = await screen.findByLabelText('Message');
    fireEvent.change(input, { target: { value: 'line one' } });
    fireEvent.keyDown(input, { key: 'Enter', code: 'Enter', shiftKey: true });

    expect(mocks.postMessage).not.toHaveBeenCalled();
    expect(input).toHaveValue('line one');
  });

  it('does not submit on Enter when empty, composing, pending, or mid-turn', async () => {
    mocks.sessions = [ACTIVE_SESSION];
    renderChat(`/chat/${ACTIVE_SESSION.id}`);

    const input = await screen.findByLabelText('Message');
    fireEvent.keyDown(input, { key: 'Enter', code: 'Enter' });
    fireEvent.change(input, { target: { value: '   ' } });
    fireEvent.keyDown(input, { key: 'Enter', code: 'Enter' });
    fireEvent.keyDown(input, {
      key: 'Enter',
      code: 'Enter',
      isComposing: true,
      keyCode: 229,
    });
    expect(mocks.postMessage).not.toHaveBeenCalled();

    cleanup();
    mocks.postMessagePending = true;
    renderChat(`/chat/${ACTIVE_SESSION.id}`);
    const pending = await screen.findByLabelText('Message');
    expect(pending).toBeDisabled();
    fireEvent.keyDown(pending, { key: 'Enter', code: 'Enter' });
    expect(mocks.postMessage).not.toHaveBeenCalled();
    mocks.postMessagePending = false;

    cleanup();
    mocks.postMessage.mockResolvedValue({
      message: {
        id: '00000000-0000-4000-8000-000000000031',
        sessionId: ACTIVE_SESSION.id,
        seq: 2,
        role: 'human',
        body: 'First',
        agentRunId: '00000000-0000-4000-8000-000000000040',
        actionMetadata: null,
        attachmentIds: [],
        attachments: [],
        createdAt: '2026-09-08T00:02:00Z',
      },
      runId: '00000000-0000-4000-8000-000000000040',
    });
    renderChat(`/chat/${ACTIVE_SESSION.id}`);
    const busy = await screen.findByLabelText('Message');
    fireEvent.change(busy, { target: { value: 'First' } });
    fireEvent.click(screen.getByRole('button', { name: 'Send' }));
    await waitFor(() => expect(mocks.postMessage).toHaveBeenCalledWith({ body: 'First' }));
    expect(await screen.findByTestId('chat-streaming-bubble')).toBeInTheDocument();
    mocks.postMessage.mockClear();
    fireEvent.keyDown(screen.getByLabelText('Message'), { key: 'Enter', code: 'Enter' });
    expect(mocks.postMessage).not.toHaveBeenCalled();
  });
});
