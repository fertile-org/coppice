import { describe, expect, it } from 'vitest';
import {
  acceptChatProposalResponseSchema,
  chatActionMetadataSchema,
  chatMessageListSchema,
  chatMessageSchema,
  chatSessionListSchema,
  chatSessionSchema,
  parseChatActionMetadata,
  parseChatProposals,
  postChatMessageResponseSchema,
} from './chat';

const session = {
  id: '00000000-0000-4000-8000-000000000001',
  boardId: null,
  ownerUserId: '00000000-0000-4000-8000-000000000002',
  agentId: '00000000-0000-4000-8000-000000000003',
  repoId: null,
  status: 'active',
  createdAt: '2026-09-08T00:00:00Z',
  updatedAt: '2026-09-08T00:00:00Z',
};

const message = {
  id: '00000000-0000-4000-8000-000000000010',
  sessionId: '00000000-0000-4000-8000-000000000001',
  seq: 1,
  role: 'human',
  body: 'Hello',
  agentRunId: '00000000-0000-4000-8000-000000000020',
  actionMetadata: null,
  createdAt: '2026-09-08T00:01:00Z',
};

const knowledgeItem = {
  id: '00000000-0000-4000-8000-000000000080',
  version: 1,
  status: 'pending',
  revisionId: '00000000-0000-4000-8000-000000000081',
  revisionNumber: 1,
  activeRevisionId: null,
  scope: 'board',
  boardId: '00000000-0000-4000-8000-000000000003',
  boardName: 'Coppice',
  agentId: null,
  agentName: null,
  knowledgeType: 'coding_convention',
  title: 'Chat cwd rule',
  content: 'Resolve under worktrees',
  sourceType: 'chat_session',
  sourceId: '00000000-0000-4000-8000-000000000001',
  sourceRunId: null,
  confidence: 'medium',
  approvedBy: null,
  approvedAt: null,
  approvalMode: null,
  policyDecision: null,
  policyReason: null,
  rejectionReason: null,
  expiresAt: null,
  supersedesItemId: null,
  supersededBy: null,
  staleAt: null,
  compactionBatchId: null,
  compactionAgentId: null,
  compactionAgentName: null,
  sourceTicketIds: [],
  usageCount: 0,
  openFlagCount: 0,
  lastUsedAt: null,
  createdAt: '2026-09-08T00:00:00Z',
  updatedAt: '2026-09-08T00:00:00Z',
  webCitations: [],
};

describe('chat schemas', () => {
  it('parses a session and session list', () => {
    expect(chatSessionSchema.parse(session).status).toBe('active');
    expect(chatSessionListSchema.parse({ sessions: [session] }).sessions).toHaveLength(1);
  });

  it('parses session list with preview fields', () => {
    chatSessionListSchema.parse({
      sessions: [
        {
          id: '00000000-0000-4000-8000-000000000001',
          boardId: null,
          ownerUserId: '00000000-0000-4000-8000-000000000002',
          agentId: '00000000-0000-4000-8000-000000000010',
          repoId: null,
          status: 'active',
          createdAt: '2026-01-01T00:00:00Z',
          updatedAt: '2026-01-01T00:00:00Z',
          lastMessagePreview: 'Hello',
          hasActiveRun: true,
        },
      ],
    });
  });

  it('parses messages and post-message responses', () => {
    expect(chatMessageSchema.parse(message).role).toBe('human');
    expect(chatMessageSchema.parse(message).attachmentIds).toEqual([]);
    expect(chatMessageSchema.parse(message).attachments).toEqual([]);
    const withAttachment = {
      ...message,
      attachmentIds: ['00000000-0000-4000-8000-000000000090'],
      attachments: [
        {
          id: '00000000-0000-4000-8000-000000000090',
          filename: 'shot.png',
          contentType: 'image/png',
          sizeBytes: 1024,
        },
      ],
    };
    expect(chatMessageSchema.parse(withAttachment).attachments[0]?.filename).toBe(
      'shot.png',
    );
    expect(
      chatMessageListSchema.parse({ messages: [message] }).messages[0]?.body,
    ).toBe('Hello');
    expect(
      postChatMessageResponseSchema.parse({
        message,
        runId: '00000000-0000-4000-8000-000000000020',
      }).runId,
    ).toBe('00000000-0000-4000-8000-000000000020');
  });

  it('rejects unknown session status', () => {
    expect(() =>
      chatSessionSchema.parse({ ...session, status: 'paused' }),
    ).toThrow();
  });

  it('parses action metadata and human action responses', () => {
    expect(
      chatActionMetadataSchema.parse({
        action: 'create_ticket',
        ticketId: '00000000-0000-4000-8000-000000000050',
      }).ticketId,
    ).toBe('00000000-0000-4000-8000-000000000050');
    expect(parseChatActionMetadata({ action: 'nope' })).toBeNull();

    expect(
      acceptChatProposalResponseSchema.parse({
        ticket: {
          id: '00000000-0000-4000-8000-000000000050',
          boardId: '00000000-0000-4000-8000-000000000003',
          title: 'Fix chat cwd',
          status: 'backlog',
          hasActiveRun: false,
          repoId: null,
        },
        message: {
          ...message,
          role: 'agent',
          actionMetadata: {
            proposals: [
              {
                id: '00000000-0000-4000-8000-000000000052',
                type: 'create_ticket',
                status: 'created',
                title: 'Fix chat cwd',
                ticketId: '00000000-0000-4000-8000-000000000050',
              },
            ],
          },
        },
      }).ticket?.title,
    ).toBe('Fix chat cwd');

    expect(
      acceptChatProposalResponseSchema.parse({
        knowledge: knowledgeItem,
        message,
      }).knowledge?.sourceType,
    ).toBe('chat_session');
  });

  it('parses agent proposals and ignores malformed metadata', () => {
    const proposals = parseChatProposals({
      proposals: [
        {
          id: '00000000-0000-4000-8000-000000000052',
          type: 'create_ticket',
          status: 'pending',
          title: 'Harden chat cwd resolution',
          description: '## Context',
          boardId: null,
        },
      ],
    });
    expect(proposals).toHaveLength(1);
    expect(proposals[0]?.status).toBe('pending');
    expect(parseChatProposals({ action: 'create_ticket' })).toEqual([]);
    expect(parseChatProposals(null)).toEqual([]);
  });

  it('parses ticket proposals with children and designSetId', () => {
    const proposals = parseChatProposals({
      proposals: [
        {
          id: '00000000-0000-4000-8000-000000000052',
          type: 'create_ticket',
          status: 'pending',
          title: 'Parent',
          designSetId: '00000000-0000-4000-8000-000000000060',
          children: [
            {
              id: '00000000-0000-4000-8000-000000000061',
              title: 'Child A',
              description: 'API',
            },
            {
              id: '00000000-0000-4000-8000-000000000062',
              title: 'Child B',
            },
          ],
        },
      ],
    });
    expect(proposals[0]?.children).toHaveLength(2);
    expect(proposals[0]?.designSetId).toBe('00000000-0000-4000-8000-000000000060');
  });

  it('parses call_tool proposals with args and failed status', () => {
    const proposals = parseChatProposals({
      proposals: [
        {
          id: '00000000-0000-4000-8000-000000000070',
          type: 'call_tool',
          status: 'failed',
          plugin: 'social',
          tool: 'post_tweet',
          summary: 'Post launch tweet',
          args: { text: 'hello' },
          error: '401 token expired',
        },
      ],
    });
    expect(proposals).toHaveLength(1);
    expect(proposals[0]?.type).toBe('call_tool');
    expect(proposals[0]?.status).toBe('failed');
    expect(proposals[0]?.args).toEqual({ text: 'hello' });
    expect(proposals[0]?.error).toBe('401 token expired');
  });

  it('parses browser_act proposals with screenshot and page_changed status', () => {
    const proposals = parseChatProposals({
      proposals: [
        {
          id: '00000000-0000-4000-8000-000000000072',
          type: 'browser_act',
          status: 'pending',
          action: 'click',
          summary: 'Click “Publish” on substack.com',
          url: 'https://substack.com/publish/post/1882',
          tabId: 't1',
          ref: 'e3',
          element: { role: 'button', name: 'Publish', tag: 'button' },
          typedFields: [{ label: 'Title', value: 'Coppice beta is out' }],
          holdReason: 'Label matches “publish”',
          screenshotPath: '/data/shots/0190-abc_1.png',
        },
        {
          id: '00000000-0000-4000-8000-000000000073',
          type: 'browser_act',
          status: 'page_changed',
          action: 'click',
          summary: 'Click “Publish” on substack.com',
          error: 'The page changed since this was shown.',
        },
      ],
    });
    expect(proposals).toHaveLength(2);
    expect(proposals[0]?.type).toBe('browser_act');
    expect(proposals[0]?.typedFields?.[0]?.value).toBe('Coppice beta is out');
    expect(proposals[0]?.screenshotPath).toBe('/data/shots/0190-abc_1.png');
    expect(proposals[1]?.status).toBe('page_changed');
  });

  it('parses browser_act when screenshotPath/tabId are JSON null', () => {
    const proposals = parseChatProposals({
      proposals: [
        {
          id: '00000000-0000-4000-8000-000000000074',
          type: 'browser_act',
          status: 'pending',
          action: 'click',
          summary: 'Click “Delete” on example.com',
          url: 'https://example.com/settings',
          tabId: null,
          screenshotPath: null,
          holdReason: 'Label matches “delete”',
          element: { role: 'button', name: 'Delete' },
        },
      ],
    });
    expect(proposals).toHaveLength(1);
    expect(proposals[0]?.status).toBe('pending');
    expect(proposals[0]?.screenshotPath ?? null).toBeNull();
    expect(proposals[0]?.tabId ?? null).toBeNull();
  });
});
