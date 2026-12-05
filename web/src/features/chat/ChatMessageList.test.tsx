import '@testing-library/jest-dom/vitest';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ReactElement } from 'react';
import type { ChatMessage } from '../../lib/schemas/chat';
import { makeDesignSet, makeOption } from '../designs/designFixtures';
import { ChatMessageBubble, ChatMessageList, ThinkingIndicator } from './ChatMessageList';

vi.mock('../tickets/useOpenTicket', () => ({
  useOpenTicket: () => vi.fn(),
}));

const postMessageMocks = vi.hoisted(() => ({
  mutateAsync: vi.fn(),
  isPending: false,
}));

const proposalMocks = vi.hoisted(() => ({
  accept: vi.fn(),
  reject: vi.fn(),
  acceptPending: false,
  rejectPending: false,
}));

vi.mock('./useChat', async (importOriginal) => {
  const actual = await importOriginal<typeof import('./useChat')>();
  return {
    ...actual,
    usePostChatMessage: () => ({
      mutateAsync: postMessageMocks.mutateAsync,
      isPending: postMessageMocks.isPending,
    }),
    useAcceptChatProposal: () => ({
      mutateAsync: proposalMocks.accept,
      isPending: proposalMocks.acceptPending,
    }),
    useRejectChatProposal: () => ({
      mutateAsync: proposalMocks.reject,
      isPending: proposalMocks.rejectPending,
    }),
  };
});

vi.mock('../boards/useBoards', () => ({
  useBoards: () => ({ data: [] }),
}));

const messages: ChatMessage[] = Array.from({ length: 40 }, (_, index) => ({
  id: `00000000-0000-4000-8000-${String(index).padStart(12, '0')}`,
  sessionId: '00000000-0000-4000-8000-000000000099',
  seq: index + 1,
  role: index % 2 === 0 ? 'human' : 'agent',
  body: index % 2 === 0 ? `Human turn ${index}` : `**Agent** reply ${index}`,
  agentRunId: null,
  actionMetadata: null,
  attachmentIds: [],
  attachments: [],
  createdAt: '2026-09-08T00:00:00Z',
}));

function renderList(ui: ReactElement) {
  const client = new QueryClient();
  return render(
    <QueryClientProvider client={client}>
      <MemoryRouter>{ui}</MemoryRouter>
    </QueryClientProvider>,
  );
}

describe('ChatMessageList', () => {
  beforeEach(() => {
    postMessageMocks.mutateAsync.mockReset();
    postMessageMocks.mutateAsync.mockResolvedValue({});
    postMessageMocks.isPending = false;
    proposalMocks.accept.mockReset();
    proposalMocks.reject.mockReset();
    proposalMocks.accept.mockResolvedValue({});
    proposalMocks.reject.mockResolvedValue({});
    proposalMocks.acceptPending = false;
    proposalMocks.rejectPending = false;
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
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('shows a design card on the agent message only', () => {
    const runId = '22222222-2222-4222-8222-222222222222';
    const design = makeDesignSet({
      runId,
      options: [makeOption('a', 'Quiet', 'A')],
    });
    const shared = {
      sessionId: '00000000-0000-4000-8000-000000000099',
      agentRunId: runId,
      actionMetadata: null,
      attachmentIds: [] as string[],
      attachments: [],
      createdAt: '2026-09-08T00:00:00Z',
    };
    renderList(
      <>
        <ChatMessageBubble
          message={{
            ...shared,
            id: '00000000-0000-4000-8000-000000000001',
            seq: 1,
            role: 'human',
            body: 'Hello from me',
          }}
          designs={[design]}
        />
        <ChatMessageBubble
          message={{
            ...shared,
            id: '00000000-0000-4000-8000-000000000002',
            seq: 2,
            role: 'agent',
            body: 'Here are two options',
          }}
          designs={[design]}
        />
      </>,
    );

    const open = screen.getByRole('button', { name: 'Open' });
    expect(screen.getByLabelText('Agent').parentElement).toContainElement(open);
    expect(screen.getByLabelText('You').parentElement).not.toContainElement(open);
  });

  it('keeps proposal cards outside the agent prose size override', () => {
    const sessionId = '00000000-0000-4000-8000-000000000099';
    const boardId = '00000000-0000-4000-8000-000000000010';
    renderList(
      <ChatMessageBubble
        message={{
          id: '00000000-0000-4000-8000-000000000002',
          sessionId,
          seq: 1,
          role: 'agent',
          body: 'Draft ready for you to confirm.',
          agentRunId: null,
          actionMetadata: {
            proposals: [
              {
                id: '00000000-0000-4000-8000-000000000071',
                type: 'create_ticket',
                status: 'pending',
                title: 'Harden chat cwd resolution',
                description: 'Unbound chat sessions need a safe cwd.',
                boardId,
              },
            ],
          },
          attachmentIds: [],
          attachments: [],
          createdAt: '2026-09-08T00:00:00Z',
        }}
        proposalContext={{ sessionId, boardId, readOnly: false }}
      />,
    );

    const card = screen.getByTestId('chat-proposal-card');
    const article = screen.getByLabelText('Agent');
    expect(article.contains(card)).toBe(true);
    expect(article.className).not.toMatch(/\[&_p\]/);
    let node = card.parentElement;
    while (node && node !== article) {
      expect(node.className).not.toMatch(/\[&_p\]/);
      node = node.parentElement;
    }
    expect(node).toBe(article);
    expect(article.querySelector('p')?.closest('[class*="[&_p]"]')).not.toBeNull();
  });

  it('opens absolute http links from agent replies in a new tab', () => {
    const reply: ChatMessage[] = [
      {
        id: '00000000-0000-4000-8000-000000000002',
        sessionId: '00000000-0000-4000-8000-000000000099',
        seq: 1,
        role: 'agent',
        body: 'See [docs](https://example.com/a.md).',
        agentRunId: null,
        actionMetadata: null,
        attachmentIds: [],
        attachments: [],
        createdAt: '2026-09-08T00:00:00Z',
      },
    ];

    renderList(<ChatMessageList messages={reply} />);

    const link = screen.getByRole('link', { name: 'docs' });
    expect(link).toHaveAttribute('href', 'https://example.com/a.md');
    expect(link).toHaveAttribute('target', '_blank');
    expect(link).toHaveAttribute('rel', 'noreferrer');
  });

  it('streaming thinking bubbles stay single, collapsible, and beside reply prose', () => {
    render(<ThinkingIndicator />);
    expect(screen.getByTestId('thinking-indicator')).toHaveAttribute('aria-busy', 'true');

    const client = new QueryClient();
    const { rerender } = render(
      <QueryClientProvider client={client}>
        <MemoryRouter>
          <ChatMessageList
            messages={[]}
            streamingAgent={{
              runId: 'run-1',
              thinkingText: 'Checking updater paths…',
              replyText: '',
            }}
          />
        </MemoryRouter>
      </QueryClientProvider>,
    );
    const indicator = screen.getByTestId('thinking-indicator');
    expect(indicator.closest('article')).toBeNull();
    expect(screen.getAllByRole('status')).toHaveLength(1);
    expect(screen.getByTestId('chat-streaming-thinking')).toBeInTheDocument();
    expect(screen.queryByTestId('chat-streaming-reply')).not.toBeInTheDocument();

    rerender(
      <QueryClientProvider client={client}>
        <MemoryRouter>
          <ChatMessageList
            messages={[]}
            streamingAgent={{
              runId: 'run-1',
              thinkingText: 'Checking updater paths…',
              replyText: 'Signed builds auto-update.',
              streaming: true,
            }}
          />
        </MemoryRouter>
      </QueryClientProvider>,
    );
    expect(screen.getByTestId('chat-streaming-reply')).toHaveTextContent(
      'Signed builds auto-update.',
    );
    expect(screen.getByRole('button', { name: /Thinking/ })).toHaveAttribute(
      'aria-expanded',
      'true',
    );

    rerender(
      <QueryClientProvider client={client}>
        <MemoryRouter>
          <ChatMessageList
            messages={[]}
            streamingAgent={{
              runId: 'run-1',
              thinkingText: 'Checking updater paths…',
              replyText: 'Signed builds auto-update.',
              streaming: false,
            }}
          />
        </MemoryRouter>
      </QueryClientProvider>,
    );
    expect(screen.getByRole('button', { name: /Thinking/ })).toHaveAttribute(
      'aria-expanded',
      'false',
    );
    expect(screen.getByTestId('chat-streaming-bubble')).toBeInTheDocument();
  });

  it('virtualizes a long transcript in a scrollable log', () => {
    renderList(<ChatMessageList messages={messages} thinking />);

    const list = screen.getByTestId('chat-message-list');
    expect(list).toHaveAttribute('role', 'log');
    expect(screen.getByTestId('thinking-indicator')).toBeInTheDocument();
    expect(list.querySelector('[data-index] > .max-w-\\[720px\\]')).toBeTruthy();

    const renderedRows = list.querySelectorAll('[data-index]');
    expect(renderedRows.length).toBeGreaterThan(0);
    expect(renderedRows.length).toBeLessThan(messages.length);
    expect(screen.queryByText('Human turn 0')).toBeInTheDocument();
    expect(screen.queryByText('Human turn 39')).not.toBeInTheDocument();
  });

  it('surfaces action result chips for ticket and knowledge', () => {
    const actionMessages: ChatMessage[] = [
      {
        id: '00000000-0000-4000-8000-000000000001',
        sessionId: '00000000-0000-4000-8000-000000000099',
        seq: 1,
        role: 'system',
        body: 'Created ticket',
        agentRunId: null,
        actionMetadata: {
          action: 'create_ticket',
          ticketId: '00000000-0000-4000-8000-000000000050',
        },
        attachmentIds: [],
        attachments: [],
        createdAt: '2026-09-08T00:00:00Z',
      },
      {
        id: '00000000-0000-4000-8000-000000000002',
        sessionId: '00000000-0000-4000-8000-000000000099',
        seq: 2,
        role: 'system',
        body: 'Proposed knowledge',
        agentRunId: null,
        actionMetadata: {
          action: 'create_knowledge',
          knowledgeItemId: '00000000-0000-4000-8000-000000000060',
        },
        attachmentIds: [],
        attachments: [],
        createdAt: '2026-09-08T00:00:01Z',
      },
    ];

    renderList(<ChatMessageList messages={actionMessages} />);

    expect(screen.getByTestId('chat-action-chip-ticket')).toBeInTheDocument();
    expect(screen.getByTestId('chat-action-chip-knowledge')).toHaveAttribute(
      'href',
      '/knowledge',
    );
  });

  it('shows an interactive question card on the latest unanswered agent message only', async () => {
    const sessionId = '00000000-0000-4000-8000-000000000099';
    const olderId = '00000000-0000-4000-8000-000000000010';
    const latestId = '00000000-0000-4000-8000-000000000011';
    const withQuestions: ChatMessage[] = [
      {
        id: olderId,
        sessionId,
        seq: 1,
        role: 'agent',
        body: 'Earlier ask',
        agentRunId: null,
        actionMetadata: {
          questions: [{ question: 'Old question?', choices: ['A'] }],
          questionsStatus: 'pending',
        },
        attachmentIds: [],
        attachments: [],
        createdAt: '2026-09-08T00:00:00Z',
      },
      {
        id: latestId,
        sessionId,
        seq: 2,
        role: 'agent',
        body: 'Before I draft a ticket:',
        agentRunId: null,
        actionMetadata: {
          questions: [
            { question: 'Which screen?', choices: ['Inbox', 'Chat'] },
            { question: 'Split the work?' },
          ],
          questionsStatus: 'pending',
        },
        attachmentIds: [],
        attachments: [],
        createdAt: '2026-09-08T00:00:01Z',
      },
    ];

    renderList(
      <ChatMessageList messages={withQuestions} chatSessionId={sessionId} />,
    );

    const forms = screen.getAllByTestId('questions-form');
    expect(forms).toHaveLength(2);
    expect(forms[0]).toHaveAttribute('data-readonly', 'true');
    expect(forms[1]).not.toHaveAttribute('data-readonly');

    fireEvent.click(screen.getByRole('button', { name: 'Inbox' }));
    fireEvent.click(screen.getByRole('button', { name: 'Send answers' }));
    await waitFor(() =>
      expect(postMessageMocks.mutateAsync).toHaveBeenCalledWith({
        body: '**Which screen?**\nInbox',
        answersFor: latestId,
        answers: ['Inbox', ''],
      }),
    );
  });

  it('keeps answered and skipped question cards read-only', () => {
    const sessionId = '00000000-0000-4000-8000-000000000099';
    renderList(
      <ChatMessageList
        chatSessionId={sessionId}
        messages={[
          {
            id: '00000000-0000-4000-8000-000000000010',
            sessionId,
            seq: 1,
            role: 'agent',
            body: 'Asked',
            agentRunId: null,
            actionMetadata: {
              questions: [{ question: 'Done?' }],
              questionsStatus: 'answered',
              answers: ['Yes'],
            },
            attachmentIds: [],
            attachments: [],
            createdAt: '2026-09-08T00:00:00Z',
          },
          {
            id: '00000000-0000-4000-8000-000000000011',
            sessionId,
            seq: 2,
            role: 'agent',
            body: 'Asked again',
            agentRunId: null,
            actionMetadata: {
              questions: [{ question: 'Skipped?' }],
              questionsStatus: 'skipped',
            },
            attachmentIds: [],
            attachments: [],
            createdAt: '2026-09-08T00:00:01Z',
          },
        ]}
      />,
    );

    expect(screen.getByText('Answered')).toBeVisible();
    expect(screen.getByText('Skipped')).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Send answers' })).toBeNull();
  });

  it('renders image preview and file attachment in the transcript bubble', () => {
    const attachmentId = '00000000-0000-4000-8000-000000000080';
    const fileId = '00000000-0000-4000-8000-000000000081';
    const withAttachments: ChatMessage[] = [
      {
        id: '00000000-0000-4000-8000-000000000001',
        sessionId: '00000000-0000-4000-8000-000000000099',
        seq: 1,
        role: 'human',
        body: 'See attached',
        agentRunId: null,
        actionMetadata: null,
        attachmentIds: [attachmentId, fileId],
        attachments: [
          {
            id: attachmentId,
            filename: 'diagram.png',
            contentType: 'image/png',
            sizeBytes: 2048,
          },
          {
            id: fileId,
            filename: 'notes.txt',
            contentType: 'text/plain',
            sizeBytes: 128,
          },
        ],
        createdAt: '2026-09-08T00:00:00Z',
      },
    ];

    renderList(<ChatMessageList messages={withAttachments} />);

    const image = screen.getByRole('img', { name: 'diagram.png' });
    expect(image).toHaveAttribute('src', `/api/attachments/${attachmentId}`);
    expect(screen.getByText('notes.txt')).toBeInTheDocument();
  });

  it('renders call_tool pending args and sends edited JSON on approve', async () => {
    const sessionId = '00000000-0000-4000-8000-000000000099';
    const messageId = '00000000-0000-4000-8000-000000000002';
    const proposalId = '00000000-0000-4000-8000-000000000071';
    renderList(
      <ChatMessageBubble
        message={{
          id: messageId,
          sessionId,
          seq: 1,
          role: 'agent',
          body: 'Approve the post.',
          agentRunId: null,
          actionMetadata: {
            proposals: [
              {
                id: proposalId,
                type: 'call_tool',
                status: 'pending',
                plugin: 'social',
                tool: 'post_tweet',
                summary: 'Post the beta launch announcement on X',
                args: { text: 'Coppice beta is out.' },
              },
            ],
          },
          attachmentIds: [],
          attachments: [],
          createdAt: '2026-09-08T00:00:00Z',
        }}
        proposalContext={{ sessionId, boardId: null, readOnly: false }}
      />,
    );

    const card = screen.getByTestId('chat-proposal-card');
    expect(card).toHaveAttribute('data-type', 'call_tool');
    expect(card).toHaveAttribute('data-status', 'pending');
    expect(screen.getByText('social')).toBeInTheDocument();
    expect(screen.getByText('post_tweet')).toBeInTheDocument();
    expect(screen.getByText('text')).toBeInTheDocument();
    expect(screen.getByText('Coppice beta is out.')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Edit' }));
    const editor = screen.getByLabelText('Arguments JSON');
    fireEvent.change(editor, {
      target: {
        value: JSON.stringify({ text: 'Edited launch text.' }, null, 2),
      },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Run with these arguments' }));

    await waitFor(() => {
      expect(proposalMocks.accept).toHaveBeenCalledWith({
        messageId,
        proposalId,
        args: { text: 'Edited launch text.' },
      });
    });
    expect(proposalMocks.accept).toHaveBeenCalledTimes(1);
  });

  it('shows call_tool failed state with Try again', () => {
    const sessionId = '00000000-0000-4000-8000-000000000099';
    renderList(
      <ChatMessageBubble
        message={{
          id: '00000000-0000-4000-8000-000000000002',
          sessionId,
          seq: 1,
          role: 'agent',
          body: 'Tool failed.',
          agentRunId: null,
          actionMetadata: {
            proposals: [
              {
                id: '00000000-0000-4000-8000-000000000071',
                type: 'call_tool',
                status: 'failed',
                plugin: 'social',
                tool: 'post_tweet',
                summary: 'Post the beta launch announcement on X',
                args: { text: 'hi' },
                error: '401 token expired',
              },
            ],
          },
          attachmentIds: [],
          attachments: [],
          createdAt: '2026-09-08T00:00:00Z',
        }}
        proposalContext={{ sessionId, boardId: null, readOnly: false }}
      />,
    );

    const card = screen.getByTestId('chat-proposal-card');
    expect(card).toHaveAttribute('data-status', 'failed');
    expect(screen.getByText(/401 token expired/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument();
  });

  it('shows call_tool running as disabled Running only (design A)', () => {
    const sessionId = '00000000-0000-4000-8000-000000000099';
    renderList(
      <ChatMessageBubble
        message={{
          id: '00000000-0000-4000-8000-000000000002',
          sessionId,
          seq: 1,
          role: 'agent',
          body: 'Tool is running.',
          agentRunId: null,
          actionMetadata: {
            proposals: [
              {
                id: '00000000-0000-4000-8000-000000000071',
                type: 'call_tool',
                status: 'running',
                plugin: 'social',
                tool: 'post_tweet',
                summary: 'Post the beta launch announcement on X',
                args: { text: 'hi' },
              },
            ],
          },
          attachmentIds: [],
          attachments: [],
          createdAt: '2026-09-08T00:00:00Z',
        }}
        proposalContext={{ sessionId, boardId: null, readOnly: false }}
      />,
    );

    const card = screen.getByTestId('chat-proposal-card');
    expect(card).toHaveAttribute('data-status', 'running');
    expect(screen.getByRole('button', { name: 'Running…' })).toBeDisabled();
    expect(screen.queryByRole('button', { name: 'Edit' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Reject' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Try again' })).not.toBeInTheDocument();
  });

  it('guards double Approve with a sync ref before isPending flips', async () => {
    let resolveAccept: (value: unknown) => void = () => {};
    proposalMocks.accept.mockImplementation(
      () =>
        new Promise((resolve) => {
          resolveAccept = resolve;
        }),
    );
    const sessionId = '00000000-0000-4000-8000-000000000099';
    const messageId = '00000000-0000-4000-8000-000000000002';
    const proposalId = '00000000-0000-4000-8000-000000000071';
    renderList(
      <ChatMessageBubble
        message={{
          id: messageId,
          sessionId,
          seq: 1,
          role: 'agent',
          body: 'Approve once.',
          agentRunId: null,
          actionMetadata: {
            proposals: [
              {
                id: proposalId,
                type: 'call_tool',
                status: 'pending',
                plugin: 'social',
                tool: 'post_tweet',
                summary: 'Post once',
                args: { text: 'once' },
              },
            ],
          },
          attachmentIds: [],
          attachments: [],
          createdAt: '2026-09-08T00:00:00Z',
        }}
        proposalContext={{ sessionId, boardId: null, readOnly: false }}
      />,
    );

    const approve = screen.getByRole('button', { name: 'Approve and run' });
    fireEvent.click(approve);
    fireEvent.click(approve);
    expect(proposalMocks.accept).toHaveBeenCalledTimes(1);
    resolveAccept({});
    await waitFor(() => expect(proposalMocks.accept).toHaveBeenCalledTimes(1));
  });

  it('renders browser_act pending with screenshot and Approve and click', async () => {
    const sessionId = '00000000-0000-4000-8000-000000000099';
    const messageId = '00000000-0000-4000-8000-000000000002';
    const proposalId = '00000000-0000-4000-8000-000000000072';
    renderList(
      <ChatMessageBubble
        message={{
          id: messageId,
          sessionId,
          seq: 1,
          role: 'agent',
          body: 'Approve the publish click.',
          agentRunId: null,
          actionMetadata: {
            proposals: [
              {
                id: proposalId,
                type: 'browser_act',
                status: 'pending',
                action: 'click',
                summary: 'Click “Publish” on substack.com',
                url: 'https://substack.com/publish/post/1882',
                element: { role: 'button', name: 'Publish', tag: 'button' },
                typedFields: [{ label: 'Title', value: 'Coppice beta is out' }],
                holdReason: 'Label matches “publish”',
                screenshotPath: '/data/shots/0190-abc_1.png',
              },
            ],
          },
          attachmentIds: [],
          attachments: [],
          createdAt: '2026-09-08T00:00:00Z',
        }}
        proposalContext={{ sessionId, boardId: null, readOnly: false }}
      />,
    );

    const card = screen.getByTestId('chat-proposal-card');
    expect(card).toHaveAttribute('data-type', 'browser_act');
    expect(card).toHaveAttribute('data-status', 'pending');
    const image = screen.getByRole('img', {
      name: 'Screenshot of the page with the target outlined',
    });
    expect(image).toHaveAttribute(
      'src',
      `/api/chat/sessions/${sessionId}/browser-act/0190-abc_1.png`,
    );
    expect(screen.getByText('Publish (button)')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Edit' })).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Approve and click' }));
    await waitFor(() => {
      expect(proposalMocks.accept).toHaveBeenCalledWith({ messageId, proposalId });
    });
  });

  it('shows browser_act page_changed without action buttons', () => {
    const sessionId = '00000000-0000-4000-8000-000000000099';
    renderList(
      <ChatMessageBubble
        message={{
          id: '00000000-0000-4000-8000-000000000002',
          sessionId,
          seq: 1,
          role: 'agent',
          body: 'Page changed.',
          agentRunId: null,
          actionMetadata: {
            proposals: [
              {
                id: '00000000-0000-4000-8000-000000000072',
                type: 'browser_act',
                status: 'page_changed',
                action: 'click',
                summary: 'Click “Publish” on substack.com',
                error:
                  'The page changed since this was shown (the tab is now on substack.com/home). Nothing was clicked. Ask the agent to try again.',
              },
            ],
          },
          attachmentIds: [],
          attachments: [],
          createdAt: '2026-09-08T00:00:00Z',
        }}
        proposalContext={{ sessionId, boardId: null, readOnly: false }}
      />,
    );

    const card = screen.getByTestId('chat-proposal-card');
    expect(card).toHaveAttribute('data-status', 'page_changed');
    expect(screen.getByText('Not clicked')).toBeInTheDocument();
    expect(screen.getByText(/The page changed since this was shown/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Approve and click' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Reject' })).not.toBeInTheDocument();
  });

  it('shows browser_act executed with Clicked badge', () => {
    const sessionId = '00000000-0000-4000-8000-000000000099';
    renderList(
      <ChatMessageBubble
        message={{
          id: '00000000-0000-4000-8000-000000000002',
          sessionId,
          seq: 1,
          role: 'agent',
          body: 'Done.',
          agentRunId: null,
          actionMetadata: {
            proposals: [
              {
                id: '00000000-0000-4000-8000-000000000072',
                type: 'browser_act',
                status: 'executed',
                action: 'click',
                summary: 'Click “Publish” on substack.com',
              },
            ],
          },
          attachmentIds: [],
          attachments: [],
          createdAt: '2026-09-08T00:00:00Z',
        }}
        proposalContext={{ sessionId, boardId: null, readOnly: false }}
      />,
    );

    const card = screen.getByTestId('chat-proposal-card');
    expect(card).toHaveAttribute('data-status', 'executed');
    expect(screen.getByText('Clicked')).toBeInTheDocument();
  });

  it('shows browser_act pending without screenshot when path is missing', () => {
    const sessionId = '00000000-0000-4000-8000-000000000099';
    renderList(
      <ChatMessageBubble
        message={{
          id: '00000000-0000-4000-8000-000000000002',
          sessionId,
          seq: 1,
          role: 'agent',
          body: 'Soft-fail shot.',
          agentRunId: null,
          actionMetadata: {
            proposals: [
              {
                id: '00000000-0000-4000-8000-000000000075',
                type: 'browser_act',
                status: 'pending',
                action: 'click',
                summary: 'Click “Delete” on example.com',
                url: 'https://example.com/settings',
                holdReason: 'Label matches “delete”',
                element: { role: 'button', name: 'Delete' },
              },
            ],
          },
          attachmentIds: [],
          attachments: [],
          createdAt: '2026-09-08T00:00:00Z',
        }}
        proposalContext={{ sessionId, boardId: null, readOnly: false }}
      />,
    );

    expect(screen.getByTestId('chat-proposal-card')).toHaveAttribute('data-status', 'pending');
    expect(screen.queryByRole('img')).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Approve and click' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Reject' })).toBeInTheDocument();
  });

  it('shows browser_act failed with Try again and Reject', () => {
    const sessionId = '00000000-0000-4000-8000-000000000099';
    renderList(
      <ChatMessageBubble
        message={{
          id: '00000000-0000-4000-8000-000000000002',
          sessionId,
          seq: 1,
          role: 'agent',
          body: 'Act failed.',
          agentRunId: null,
          actionMetadata: {
            proposals: [
              {
                id: '00000000-0000-4000-8000-000000000076',
                type: 'browser_act',
                status: 'failed',
                action: 'click',
                summary: 'Click “Publish” on substack.com',
                error: 'bridge request failed',
              },
            ],
          },
          attachmentIds: [],
          attachments: [],
          createdAt: '2026-09-08T00:00:00Z',
        }}
        proposalContext={{ sessionId, boardId: null, readOnly: false }}
      />,
    );

    const card = screen.getByTestId('chat-proposal-card');
    expect(card).toHaveAttribute('data-status', 'failed');
    expect(screen.getByText('Failed')).toBeInTheDocument();
    expect(screen.getByText(/bridge request failed/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Reject' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Edit' })).not.toBeInTheDocument();
  });

  it('shows browser_act rejected with struck summary', () => {
    const sessionId = '00000000-0000-4000-8000-000000000099';
    renderList(
      <ChatMessageBubble
        message={{
          id: '00000000-0000-4000-8000-000000000002',
          sessionId,
          seq: 1,
          role: 'agent',
          body: 'Rejected.',
          agentRunId: null,
          actionMetadata: {
            proposals: [
              {
                id: '00000000-0000-4000-8000-000000000072',
                type: 'browser_act',
                status: 'rejected',
                action: 'click',
                summary: 'Click “Publish” on substack.com',
              },
            ],
          },
          attachmentIds: [],
          attachments: [],
          createdAt: '2026-09-08T00:00:00Z',
        }}
        proposalContext={{ sessionId, boardId: null, readOnly: false }}
      />,
    );

    const card = screen.getByTestId('chat-proposal-card');
    expect(card).toHaveAttribute('data-status', 'rejected');
    expect(screen.getByText('Nothing was clicked.')).toBeInTheDocument();
    const summary = screen.getByText('Click “Publish” on substack.com');
    expect(summary).toHaveClass('line-through');
  });
});
