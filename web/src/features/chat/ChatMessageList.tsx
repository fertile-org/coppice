import { useVirtualizer } from '@tanstack/react-virtual';
import { useEffect, useRef, useState, type FormEvent } from 'react';
import { Link } from 'react-router-dom';
import { Button } from '../../components/ui/button';
import { Combobox } from '../../components/ui/combobox';
import { Input } from '../../components/ui/input';
import { Label } from '../../components/ui/label';
import { Textarea } from '../../components/ui/textarea';
import { parseApiErrorMessage } from '../../lib/api';
import { TicketMarkdown } from '../../components/TicketMarkdown';
import {
  formatQuestionAnswers,
  parseChatActionMetadata,
  parseChatProposals,
  parseChatQuestions,
  type ChatMessage,
  type ChatProposal,
  type ChatQuestionsCard,
} from '../../lib/schemas/chat';
import type { DesignSet } from '../../lib/schemas/design';
import {
  CollapsibleDetail,
  excerptPreview,
} from '../../opencode-session/components/CollapsibleDetail';
import { MarkdownContent } from '../../opencode-session/components/MarkdownContent';
import { sessionTheme } from '../../opencode-session/theme/session-theme';
import '../../opencode-session/theme/opencode-theme.css';
import { DesignCard } from '../designs/DesignCard';
import { useDesigns, type DesignScope } from '../designs/useDesigns';
import { QuestionsForm } from '../questions/QuestionsForm';
import { cn } from '../../lib/utils';
import { useBoards } from '../boards/useBoards';
import { CommentAttachments } from '../tickets/CommentAttachments';
import { useOpenTicket } from '../tickets/useOpenTicket';
import { BrowserSignInCard } from '../browser/BrowserSignInCard';
import {
  useAcceptChatProposal,
  usePostChatMessage,
  useRejectChatProposal,
} from './useChat';

const CHAT_QUESTIONS_COPY = {
  title: 'Questions from the agent',
  answerPlaceholder: 'Your answer',
  sendAnswers: 'Send answers',
  sending: 'Sending…',
};

export type StreamingAgentState = {
  runId: string;
  thinkingText?: string;
  replyText?: string;
  text?: string;
  error?: string | null;
  streaming?: boolean;
};

const ESTIMATED_ROW_HEIGHT = 72;
const AGENT_PROSE_CLASS =
  '[&_h3]:text-sm [&_ol]:text-sm [&_p]:text-sm [&_ul]:text-sm';
const SYSTEM_PROSE_CLASS =
  '[&_li]:text-text-secondary [&_ol]:text-text-secondary [&_p]:text-text-secondary [&_td]:text-text-secondary [&_ul]:text-text-secondary';

export interface ChatProposalContext {
  sessionId: string;
  /** The session's board, if it has one. Ticket proposals need a board to create. */
  boardId: string | null;
  /** Show the proposal state only; no Create, Save, or Reject buttons. */
  readOnly: boolean;
}

export function ThinkingIndicator({
  label = 'Thinking…',
}: {
  label?: string;
}) {
  return (
    <div
      role="status"
      aria-live="polite"
      aria-busy="true"
      className="flex items-center gap-2 font-body text-sm text-text-secondary"
      data-testid="thinking-indicator"
    >
      <span
        className="inline-block size-1.5 animate-pulse rounded-full bg-accent"
        aria-hidden
      />
      {label}
    </div>
  );
}

function roleLabel(role: ChatMessage['role']): string {
  switch (role) {
    case 'human':
      return 'You';
    case 'agent':
      return 'Agent';
    case 'system':
      return 'System';
  }
}

function OpenTicketChip({ ticketId }: { ticketId: string }) {
  const openTicket = useOpenTicket();
  return (
    <button
      type="button"
      className="mt-1.5 inline-flex rounded-md border border-accent/40 bg-accent-muted px-2 py-0.5 font-body text-xs text-accent hover:bg-accent/15"
      data-testid="chat-action-chip-ticket"
      onClick={() => void openTicket(ticketId)}
    >
      Open ticket
    </button>
  );
}

function ActionMetadataChip({ message }: { message: ChatMessage }) {
  const meta = parseChatActionMetadata(message.actionMetadata);
  if (!meta) return null;

  if (meta.action === 'create_ticket' && meta.ticketId) {
    return <OpenTicketChip ticketId={meta.ticketId} />;
  }

  if (meta.action === 'create_knowledge' && meta.knowledgeItemId) {
    return (
      <Link
        to="/knowledge"
        className="mt-1.5 inline-flex rounded-md border border-accent/40 bg-accent-muted px-2 py-0.5 font-body text-xs text-accent hover:bg-accent/15"
        data-testid="chat-action-chip-knowledge"
      >
        View knowledge inbox
      </Link>
    );
  }

  return null;
}

function formatArgValue(value: unknown): string {
  if (value == null) return '—';
  if (typeof value === 'string') return value || '—';
  if (typeof value === 'number' || typeof value === 'boolean') return String(value);
  try {
    return JSON.stringify(value, null, 2);
  } catch {
    return String(value);
  }
}

function browserActScreenshotFilename(screenshotPath: string): string {
  const segments = screenshotPath.split(/[/\\]/);
  return segments[segments.length - 1] ?? screenshotPath;
}

function browserActButtonLabel(element: Record<string, unknown> | undefined): string | null {
  if (!element) return null;
  const nameValue = element.name;
  const ariaValue = element.ariaLabel ?? element.aria_label;
  const name =
    typeof nameValue === 'string' && nameValue.trim()
      ? nameValue.trim()
      : typeof ariaValue === 'string' && ariaValue.trim()
        ? ariaValue.trim()
        : '(unnamed)';
  const kind =
    typeof element.role === 'string' && element.role
      ? element.role
      : typeof element.tag === 'string' && element.tag
        ? element.tag
        : 'control';
  return `${name} (${kind})`;
}

function BrowserActProposalCard({
  proposal,
  messageId,
  context,
}: {
  proposal: ChatProposal;
  messageId: string;
  context: ChatProposalContext;
}) {
  const accept = useAcceptChatProposal(context.sessionId);
  const reject = useRejectChatProposal(context.sessionId);
  const submittingRef = useRef(false);
  const [error, setError] = useState<string | null>(null);
  const busy = accept.isPending || reject.isPending;
  const interactive = !context.readOnly;
  const action = proposal.action ?? '';
  const summary = proposal.summary ?? '';
  const url = proposal.url ?? '';
  const buttonLabel = browserActButtonLabel(proposal.element);
  const typedFields = proposal.typedFields ?? [];
  const holdReason = proposal.holdReason ?? '';
  const screenshotPath = proposal.screenshotPath;
  const screenshotSrc =
    screenshotPath != null && screenshotPath !== ''
      ? `/api/chat/sessions/${context.sessionId}/browser-act/${browserActScreenshotFilename(screenshotPath)}`
      : null;

  const chips = (
    <>
      <span className="rounded-md border border-border bg-paper-50 px-1.5 font-mono text-[11px]">
        browser
      </span>
      {action ? (
        <span className="rounded-md border border-border bg-paper-50 px-1.5 font-mono text-[11px]">
          {action}
        </span>
      ) : null}
    </>
  );

  if (proposal.status === 'executed') {
    return (
      <section
        className="mt-2 rounded-lg border border-moss-200 bg-paper-50 px-3 py-2 font-body text-xs text-text-secondary"
        data-testid="chat-proposal-card"
        data-status="executed"
        data-type="browser_act"
      >
        <div className="flex flex-wrap items-center gap-2">
          <span className="rounded-full border border-moss-600 px-2 py-0.5 text-moss-700">
            Clicked
          </span>
          {chips}
        </div>
        <p className="mt-1.5 font-medium text-text-primary">{summary}</p>
      </section>
    );
  }

  if (proposal.status === 'rejected') {
    return (
      <section
        className="mt-2 rounded-lg border border-border px-3 py-2 font-body text-xs text-text-secondary"
        data-testid="chat-proposal-card"
        data-status="rejected"
        data-type="browser_act"
      >
        <div className="flex flex-wrap items-center gap-2">
          <span className="rounded-full border border-border px-2 py-0.5">Rejected</span>
          {chips}
        </div>
        <p className="mt-1.5 line-through">{summary}</p>
        <p className="mt-0.5">Nothing was clicked.</p>
      </section>
    );
  }

  if (proposal.status === 'running') {
    return (
      <section
        className="mt-2 rounded-lg border border-amber-700/30 bg-amber-50/60 px-3 py-2 font-body text-xs"
        data-testid="chat-proposal-card"
        data-status="running"
        data-type="browser_act"
      >
        <div className="flex flex-wrap items-center gap-2">
          <span className="rounded-full border border-accent bg-paper-50 px-2 py-0.5 text-accent">
            Running…
          </span>
          {chips}
        </div>
        <p className="mt-1.5 font-medium text-text-primary">{summary}</p>
        <div className="mt-2.5">
          <Button type="button" size="sm" disabled>
            Running…
          </Button>
        </div>
      </section>
    );
  }

  if (proposal.status === 'page_changed') {
    return (
      <section
        className="mt-2 rounded-lg border border-danger/40 bg-danger/5 px-3 py-2 font-body text-xs"
        data-testid="chat-proposal-card"
        data-status="page_changed"
        data-type="browser_act"
      >
        <div className="flex flex-wrap items-center gap-2">
          <span className="rounded-full border border-danger px-2 py-0.5 text-danger">
            Not clicked
          </span>
          {chips}
        </div>
        <p className="mt-1.5 font-medium text-text-primary">{summary}</p>
        {proposal.error ? (
          <p className="mt-1.5 text-danger" role="alert">
            {proposal.error}
          </p>
        ) : null}
      </section>
    );
  }

  const failed = proposal.status === 'failed';

  async function handleApprove() {
    if (submittingRef.current || busy) return;
    submittingRef.current = true;
    setError(null);
    try {
      await accept.mutateAsync({ messageId, proposalId: proposal.id });
    } catch (err) {
      setError(parseApiErrorMessage(err, 'Could not run this browser action.'));
    } finally {
      submittingRef.current = false;
    }
  }

  async function handleReject() {
    if (submittingRef.current || busy) return;
    submittingRef.current = true;
    setError(null);
    try {
      await reject.mutateAsync({ messageId, proposalId: proposal.id });
    } catch (err) {
      setError(parseApiErrorMessage(err, 'Could not reject this proposal.'));
    } finally {
      submittingRef.current = false;
    }
  }

  return (
    <section
      className={cn(
        'mt-2 rounded-lg border px-3 py-2 font-body text-xs',
        failed
          ? 'border-danger/40 bg-danger/5'
          : 'border-amber-700/30 bg-amber-50/60',
      )}
      data-testid="chat-proposal-card"
      data-status={proposal.status}
      data-type="browser_act"
    >
      <div className="flex flex-wrap items-center gap-2">
        <span
          className={cn(
            'rounded-full border bg-paper-50 px-2 py-0.5',
            failed
              ? 'border-danger text-danger'
              : 'border-amber-700/50 text-amber-800',
          )}
        >
          {failed ? 'Failed' : 'Needs approval'}
        </span>
        {chips}
      </div>
      <p className="mt-1.5 font-medium text-text-primary">{summary}</p>
      {screenshotSrc ? (
        <img
          src={screenshotSrc}
          alt="Screenshot of the page with the target outlined"
          className="mt-2 mb-2 block w-full rounded-md border border-border bg-paper-50"
        />
      ) : null}
      <dl className="mt-2 grid grid-cols-[max-content_1fr] gap-x-3 gap-y-1 rounded-md border border-border bg-paper-50 px-2.5 py-2">
        {url ? (
          <div className="contents">
            <dt className="font-mono text-[11px] text-text-secondary">url</dt>
            <dd className="whitespace-pre-wrap break-words text-text-primary">{url}</dd>
          </div>
        ) : null}
        {buttonLabel ? (
          <div className="contents">
            <dt className="font-mono text-[11px] text-text-secondary">button</dt>
            <dd className="whitespace-pre-wrap break-words text-text-primary">{buttonLabel}</dd>
          </div>
        ) : null}
        {typedFields.map((field) => (
          <div key={field.label} className="contents">
            <dt className="font-mono text-[11px] text-text-secondary">typed: {field.label}</dt>
            <dd className="whitespace-pre-wrap break-words text-text-primary">{field.value}</dd>
          </div>
        ))}
        {holdReason ? (
          <div className="contents">
            <dt className="font-mono text-[11px] text-text-secondary">why held</dt>
            <dd className="whitespace-pre-wrap break-words text-text-primary">{holdReason}</dd>
          </div>
        ) : null}
      </dl>
      {failed && proposal.error ? (
        <p className="mt-2 text-danger" role="alert">
          The browser action failed: {proposal.error}
        </p>
      ) : null}
      {error ? (
        <p className="mt-2 text-danger" role="alert">
          {error}
        </p>
      ) : null}
      {interactive ? (
        <div className="mt-2.5 flex flex-wrap gap-2">
          <Button
            type="button"
            size="sm"
            disabled={busy}
            onClick={() => void handleApprove()}
          >
            {accept.isPending
              ? 'Running…'
              : failed
                ? 'Try again'
                : 'Approve and click'}
          </Button>
          <Button
            type="button"
            variant="secondary"
            size="sm"
            disabled={busy}
            onClick={() => void handleReject()}
          >
            Reject
          </Button>
        </div>
      ) : null}
    </section>
  );
}

function CallToolProposalCard({
  proposal,
  messageId,
  context,
}: {
  proposal: ChatProposal;
  messageId: string;
  context: ChatProposalContext;
}) {
  const accept = useAcceptChatProposal(context.sessionId);
  const reject = useRejectChatProposal(context.sessionId);
  // Sync lock: accept.isPending flips one render late and lets double Approve through.
  const submittingRef = useRef(false);
  const [editing, setEditing] = useState(false);
  const [argsJson, setArgsJson] = useState(() =>
    JSON.stringify(proposal.args ?? {}, null, 2),
  );
  const [jsonError, setJsonError] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const busy = accept.isPending || reject.isPending;
  const interactive = !context.readOnly;
  const plugin = proposal.plugin ?? '';
  const tool = proposal.tool ?? '';
  const summary = proposal.summary ?? '';
  const args = proposal.args ?? {};
  const argEntries = Object.entries(args);

  if (proposal.status === 'executed') {
    return (
      <section
        className="mt-2 rounded-lg border border-moss-200 bg-paper-50 px-3 py-2 font-body text-xs text-text-secondary"
        data-testid="chat-proposal-card"
        data-status="executed"
        data-type="call_tool"
      >
        <div className="flex flex-wrap items-center gap-2">
          <span className="rounded-full border border-moss-600 px-2 py-0.5 text-moss-700">
            Ran
          </span>
          <span className="rounded-md border border-border bg-paper-50 px-1.5 font-mono text-[11px]">
            {plugin}
          </span>
          <span className="rounded-md border border-border bg-paper-50 px-1.5 font-mono text-[11px]">
            {tool}
          </span>
        </div>
        <p className="mt-1.5 font-medium text-text-primary">{summary}</p>
      </section>
    );
  }

  if (proposal.status === 'rejected') {
    return (
      <section
        className="mt-2 rounded-lg border border-border px-3 py-2 font-body text-xs text-text-secondary"
        data-testid="chat-proposal-card"
        data-status="rejected"
        data-type="call_tool"
      >
        <div className="flex flex-wrap items-center gap-2">
          <span className="rounded-full border border-border px-2 py-0.5">Rejected</span>
          <span className="rounded-md border border-border bg-paper-50 px-1.5 font-mono text-[11px]">
            {plugin}
          </span>
          <span className="rounded-md border border-border bg-paper-50 px-1.5 font-mono text-[11px]">
            {tool}
          </span>
        </div>
        <p className="mt-1.5 line-through">{summary}</p>
        <p className="mt-0.5">Nothing ran.</p>
      </section>
    );
  }

  // Design A: live run shows info Running… and a single disabled button only.
  if (proposal.status === 'running') {
    return (
      <section
        className="mt-2 rounded-lg border border-amber-700/30 bg-amber-50/60 px-3 py-2 font-body text-xs"
        data-testid="chat-proposal-card"
        data-status="running"
        data-type="call_tool"
      >
        <div className="flex flex-wrap items-center gap-2">
          <span className="rounded-full border border-accent bg-paper-50 px-2 py-0.5 text-accent">
            Running…
          </span>
          <span className="rounded-md border border-border bg-paper-50 px-1.5 font-mono text-[11px]">
            {plugin}
          </span>
          <span className="rounded-md border border-border bg-paper-50 px-1.5 font-mono text-[11px]">
            {tool}
          </span>
        </div>
        <p className="mt-1.5 font-medium text-text-primary">{summary}</p>
        <div className="mt-2.5">
          <Button type="button" size="sm" disabled>
            Running…
          </Button>
        </div>
      </section>
    );
  }

  const failed = proposal.status === 'failed';
  const badgeLabel = editing ? 'Editing' : failed ? 'Failed' : 'Needs approval';
  const badgeClass = failed
    ? 'border-danger text-danger'
    : 'border-amber-700/50 text-amber-800';

  async function runWithArgs(parsedArgs: Record<string, unknown>) {
    if (submittingRef.current) return;
    submittingRef.current = true;
    setError(null);
    try {
      await accept.mutateAsync({
        messageId,
        proposalId: proposal.id,
        args: parsedArgs,
      });
      setEditing(false);
      setJsonError(null);
    } catch (err) {
      setError(parseApiErrorMessage(err, 'Could not run this tool.'));
    } finally {
      submittingRef.current = false;
    }
  }

  async function handleApprove() {
    if (submittingRef.current || busy) return;
    if (editing) {
      try {
        const parsed = JSON.parse(argsJson) as unknown;
        if (
          parsed == null ||
          typeof parsed !== 'object' ||
          Array.isArray(parsed)
        ) {
          setJsonError('Arguments must be a JSON object.');
          return;
        }
        setJsonError(null);
        await runWithArgs(parsed as Record<string, unknown>);
      } catch {
        setJsonError('Fix the JSON to run it.');
      }
      return;
    }
    await runWithArgs(args);
  }

  async function handleReject() {
    if (submittingRef.current || busy) return;
    submittingRef.current = true;
    setError(null);
    try {
      await reject.mutateAsync({ messageId, proposalId: proposal.id });
    } catch (err) {
      setError(parseApiErrorMessage(err, 'Could not reject this proposal.'));
    } finally {
      submittingRef.current = false;
    }
  }

  return (
    <section
      className={cn(
        'mt-2 rounded-lg border px-3 py-2 font-body text-xs',
        failed
          ? 'border-danger/40 bg-danger/5'
          : 'border-amber-700/30 bg-amber-50/60',
      )}
      data-testid="chat-proposal-card"
      data-status={proposal.status}
      data-type="call_tool"
    >
      <div className="flex flex-wrap items-center gap-2">
        <span className={cn('rounded-full border bg-paper-50 px-2 py-0.5', badgeClass)}>
          {badgeLabel}
        </span>
        <span className="rounded-md border border-border bg-paper-50 px-1.5 font-mono text-[11px]">
          {plugin}
        </span>
        <span className="rounded-md border border-border bg-paper-50 px-1.5 font-mono text-[11px]">
          {tool}
        </span>
      </div>
      <p className="mt-1.5 font-medium text-text-primary">{summary}</p>
      {editing ? (
        <div className="mt-2 space-y-1">
          <Label htmlFor={`proposal-args-${proposal.id}`}>Arguments (JSON)</Label>
          <Textarea
            id={`proposal-args-${proposal.id}`}
            aria-label="Arguments JSON"
            className="min-h-[140px] font-mono text-[13px]"
            value={argsJson}
            onChange={(event) => {
              setArgsJson(event.target.value);
              setJsonError(null);
            }}
            disabled={busy}
          />
          {jsonError ? (
            <p className="text-danger" role="alert">
              {jsonError}
            </p>
          ) : null}
        </div>
      ) : (
        <dl className="mt-2 grid grid-cols-[max-content_1fr] gap-x-3 gap-y-1 rounded-md border border-border bg-paper-50 px-2.5 py-2">
          {argEntries.length === 0 ? (
            <dd className="col-span-2 text-text-secondary">No arguments</dd>
          ) : (
            argEntries.map(([key, value]) => (
              <div key={key} className="contents">
                <dt className="font-mono text-[11px] text-text-secondary">{key}</dt>
                <dd className="whitespace-pre-wrap break-words text-text-primary">
                  {formatArgValue(value)}
                </dd>
              </div>
            ))
          )}
        </dl>
      )}
      {failed && proposal.error ? (
        <p className="mt-2 text-danger" role="alert">
          The tool returned an error: {proposal.error}
        </p>
      ) : null}
      {error ? (
        <p className="mt-2 text-danger" role="alert">
          {error}
        </p>
      ) : null}
      {interactive ? (
        <div className="mt-2.5 flex flex-wrap gap-2">
          <Button
            type="button"
            size="sm"
            disabled={busy || (editing && Boolean(jsonError))}
            onClick={() => void handleApprove()}
          >
            {accept.isPending
              ? 'Running…'
              : editing
                ? 'Run with these arguments'
                : failed
                  ? 'Try again'
                  : 'Approve and run'}
          </Button>
          {editing ? (
            <Button
              type="button"
              variant="secondary"
              size="sm"
              disabled={busy}
              onClick={() => {
                setEditing(false);
                setArgsJson(JSON.stringify(args, null, 2));
                setJsonError(null);
              }}
            >
              Cancel edit
            </Button>
          ) : (
            <>
              <Button
                type="button"
                variant="secondary"
                size="sm"
                disabled={busy}
                onClick={() => setEditing(true)}
              >
                Edit
              </Button>
              <Button
                type="button"
                variant="secondary"
                size="sm"
                disabled={busy}
                onClick={() => void handleReject()}
              >
                Reject
              </Button>
            </>
          )}
        </div>
      ) : null}
    </section>
  );
}

function ChatProposalCard({
  proposal,
  messageId,
  context,
}: {
  proposal: ChatProposal;
  messageId: string;
  context: ChatProposalContext;
}) {
  if (proposal.type === 'call_tool') {
    return (
      <CallToolProposalCard
        proposal={proposal}
        messageId={messageId}
        context={context}
      />
    );
  }
  if (proposal.type === 'browser_sign_in') {
    if (proposal.status === 'dismissed') return null;
    return (
      <BrowserSignInCard
        id={proposal.id}
        summary={proposal.summary ?? 'Waiting for you to sign in'}
        reason={proposal.reason}
        url={proposal.url}
        tabId={proposal.tabId}
        status={
          proposal.status === 'executed' ||
          proposal.status === 'rejected' ||
          proposal.status === 'running'
            ? proposal.status
            : 'pending'
        }
        sessionId={context.sessionId}
      />
    );
  }
  if (proposal.type === 'browser_act') {
    return (
      <BrowserActProposalCard
        proposal={proposal}
        messageId={messageId}
        context={context}
      />
    );
  }
  return (
    <TicketOrKnowledgeProposalCard
      proposal={proposal}
      messageId={messageId}
      context={context}
    />
  );
}

function TicketOrKnowledgeProposalCard({
  proposal,
  messageId,
  context,
}: {
  proposal: ChatProposal;
  messageId: string;
  context: ChatProposalContext;
}) {
  const openTicket = useOpenTicket();
  const { data: boards = [] } = useBoards();
  const accept = useAcceptChatProposal(context.sessionId);
  const reject = useRejectChatProposal(context.sessionId);
  const isTicket = proposal.type === 'create_ticket';
  const children = proposal.children ?? [];
  const needsBoard = isTicket || (proposal.scope ?? 'board') !== 'workspace';
  const defaultBoardId = proposal.boardId ?? context.boardId ?? '';
  const [editing, setEditing] = useState(false);
  const [title, setTitle] = useState(proposal.title ?? '');
  const [body, setBody] = useState(proposal.description ?? proposal.content ?? '');
  const [boardId, setBoardId] = useState(defaultBoardId);
  const [selectedChildIds, setSelectedChildIds] = useState<string[]>(() =>
    children.map((child) => child.id),
  );
  const [error, setError] = useState<string | null>(null);
  const busy = accept.isPending || reject.isPending;
  const selectedCount = selectedChildIds.length;
  const createCount = isTicket ? 1 + selectedCount : 1;

  if (proposal.status === 'created') {
    const childTicketIds = proposal.childTicketIds ?? [];
    return (
      <section
        className="mt-2 rounded-lg border border-moss-200 bg-paper-50 px-3 py-2 font-body text-xs text-text-secondary"
        data-testid="chat-proposal-card"
        data-status="created"
      >
        <p className="font-medium text-text-primary">{proposal.title}</p>
        {isTicket && proposal.ticketId ? (
          <div className="mt-1 flex flex-wrap gap-1">
            <button
              type="button"
              className="inline-flex rounded-md border border-accent/40 bg-accent-muted px-2 py-0.5 text-accent hover:bg-accent/15"
              data-testid="chat-proposal-open-ticket"
              onClick={() => void openTicket(proposal.ticketId!)}
            >
              Created ticket · Open
            </button>
            {childTicketIds.map((id, index) => (
              <button
                key={id}
                type="button"
                className="inline-flex rounded-md border border-accent/40 bg-accent-muted px-2 py-0.5 text-accent hover:bg-accent/15"
                data-testid={`chat-proposal-open-child-${index}`}
                onClick={() => void openTicket(id)}
              >
                Child {index + 1} · Open
              </button>
            ))}
          </div>
        ) : (
          <Link
            to="/knowledge"
            className="mt-1 inline-flex rounded-md border border-accent/40 bg-accent-muted px-2 py-0.5 text-accent hover:bg-accent/15"
            data-testid="chat-proposal-knowledge-link"
          >
            Proposed knowledge · View inbox
          </Link>
        )}
      </section>
    );
  }

  if (proposal.status === 'rejected') {
    return (
      <section
        className="mt-2 rounded-lg border border-border px-3 py-2 font-body text-xs text-text-secondary"
        data-testid="chat-proposal-card"
        data-status="rejected"
      >
        <p className="line-through">{proposal.title}</p>
        <p className="mt-0.5">Rejected</p>
      </section>
    );
  }

  const interactive = !context.readOnly;
  const showBoardPicker = needsBoard && !proposal.boardId && !context.boardId;

  function toggleChild(childId: string, checked: boolean) {
    setSelectedChildIds((current) =>
      checked
        ? current.includes(childId)
          ? current
          : [...current, childId]
        : current.filter((id) => id !== childId),
    );
  }

  async function handleAccept(event?: FormEvent) {
    event?.preventDefault();
    if (needsBoard && !boardId) {
      setError('Select a board.');
      return;
    }
    setError(null);
    try {
      await accept.mutateAsync({
        messageId,
        proposalId: proposal.id,
        title: title.trim() || undefined,
        description: body.trim() || undefined,
        boardId: boardId || undefined,
        selectedChildIds: children.length > 0 ? selectedChildIds : undefined,
      });
    } catch (err) {
      setError(
        parseApiErrorMessage(
          err,
          isTicket ? 'Could not create ticket.' : 'Could not propose knowledge.',
        ),
      );
    }
  }

  async function handleReject() {
    setError(null);
    try {
      await reject.mutateAsync({ messageId, proposalId: proposal.id });
    } catch (err) {
      setError(parseApiErrorMessage(err, 'Could not reject this proposal.'));
    }
  }

  const createLabel = !isTicket
    ? 'Save knowledge'
    : createCount === 1
      ? 'Create ticket'
      : `Create ${createCount} tickets`;

  return (
    <form
      className="mt-2 space-y-2 rounded-lg border border-accent/40 bg-paper-50 px-3 py-2 font-body text-xs"
      data-testid="chat-proposal-card"
      data-status="pending"
      onSubmit={(event) => void handleAccept(event)}
    >
      <p className="font-medium text-text-primary">
        {isTicket
          ? children.length > 0
            ? 'Proposed ticket · with child tickets'
            : 'Proposed ticket'
          : 'Proposed knowledge'}
      </p>
      {editing ? (
        <div className="space-y-2">
          <Label htmlFor={`proposal-title-${proposal.id}`}>Title</Label>
          <Input
            id={`proposal-title-${proposal.id}`}
            aria-label="Title"
            value={title}
            onChange={(event) => setTitle(event.target.value)}
            disabled={busy}
          />
          <Label htmlFor={`proposal-body-${proposal.id}`}>
            {isTicket ? 'Description' : 'Content'}
          </Label>
          <Textarea
            id={`proposal-body-${proposal.id}`}
            aria-label={isTicket ? 'Description' : 'Content'}
            value={body}
            onChange={(event) => setBody(event.target.value)}
            rows={4}
            disabled={busy}
          />
        </div>
      ) : (
        <div>
          <p className="text-sm text-text-primary">{title}</p>
          {body.trim() ? (
            <p className="mt-0.5 line-clamp-3 whitespace-pre-wrap text-text-secondary">
              {body}
            </p>
          ) : null}
        </div>
      )}
      {proposal.designSetId ? (
        <span className="inline-block rounded-full bg-paper-100 px-2 py-0.5 text-[11px] text-text-secondary">
          Design attached
        </span>
      ) : null}
      {children.length > 0 ? (
        <div
          className="space-y-1 border-t border-border pt-2"
          data-testid="chat-proposal-children"
        >
          <p className="font-medium text-text-secondary">
            Child tickets ({selectedCount} of {children.length})
          </p>
          {children.map((child) => {
            const checked = selectedChildIds.includes(child.id);
            return (
              <label
                key={child.id}
                className={cn(
                  'flex gap-2 py-1',
                  !checked && 'text-text-secondary line-through opacity-70',
                )}
              >
                <input
                  type="checkbox"
                  className="mt-0.5"
                  checked={checked}
                  disabled={busy || !interactive}
                  aria-label={child.title}
                  onChange={(event) => toggleChild(child.id, event.target.checked)}
                />
                <span>
                  <span className="font-medium text-text-primary">{child.title}</span>
                  {child.description?.trim() ? (
                    <span className="mt-0.5 block text-text-secondary">
                      {child.description}
                    </span>
                  ) : null}
                </span>
              </label>
            );
          })}
        </div>
      ) : null}
      {interactive && showBoardPicker ? (
        <div className="space-y-1">
          <Label htmlFor={`proposal-board-${proposal.id}`}>Board</Label>
          <Combobox
            id={`proposal-board-${proposal.id}`}
            aria-label="Board"
            value={boardId}
            onValueChange={setBoardId}
            placeholder="Select board"
            searchPlaceholder="Search boards…"
            options={boards.map((board) => ({ value: board.id, label: board.name }))}
          />
        </div>
      ) : null}
      {error ? (
        <p className="text-danger" role="alert">
          {error}
        </p>
      ) : null}
      {interactive ? (
        <div className="flex flex-wrap justify-end gap-2 pt-1">
          <Button
            type="button"
            variant="secondary"
            size="sm"
            disabled={busy}
            onClick={() => setEditing((value) => !value)}
          >
            {editing ? 'Done editing' : 'Edit'}
          </Button>
          <Button
            type="button"
            variant="secondary"
            size="sm"
            disabled={busy}
            onClick={() => void handleReject()}
          >
            Reject
          </Button>
          <Button type="submit" size="sm" disabled={busy || (needsBoard && !boardId)}>
            {accept.isPending ? 'Saving…' : createLabel}
          </Button>
        </div>
      ) : null}
    </form>
  );
}

function designsForRun(
  sets: DesignSet[] | undefined,
  runId: string | null | undefined,
): DesignSet[] | undefined {
  if (!runId || !sets?.length) return undefined;
  const matched = sets.filter((set) => set.runId === runId);
  return matched.length > 0 ? matched : undefined;
}

function StreamingThinking({
  text,
  streaming,
}: {
  text: string;
  streaming: boolean;
}) {
  const content = text.replaceAll('[REDACTED]', '').trim();
  if (!content) return null;
  return (
    <div className="oc-session" data-testid="chat-streaming-thinking">
      <CollapsibleDetail
        label="Thinking"
        preview={excerptPreview(content)}
        streaming={streaming}
      >
        <div className={sessionTheme.fontMonoSm}>
          <MarkdownContent tone="thinking">{content}</MarkdownContent>
        </div>
      </CollapsibleDetail>
    </div>
  );
}

function questionsStatusLabel(card: ChatQuestionsCard): string | undefined {
  if (card.status === 'answered') return 'Answered';
  if (card.status === 'skipped') return 'Skipped';
  return undefined;
}

/** Newest agent message with unanswered questions, if any. */
export function latestPendingQuestionsMessageId(
  messages: ChatMessage[],
): string | null {
  for (let i = messages.length - 1; i >= 0; i -= 1) {
    const message = messages[i];
    if (!message || message.role !== 'agent') continue;
    const card = parseChatQuestions(message.actionMetadata);
    if (card?.status === 'pending') return message.id;
  }
  return null;
}

export function ChatMessageBubble({
  message,
  streaming,
  streamingText,
  streamingThinking,
  streamingReply,
  streamingLive = true,
  proposalContext,
  designs,
  designScope,
  questionsInteractive = false,
  onAnswerQuestions,
  questionsDisabled = false,
}: {
  message?: ChatMessage;
  streaming?: boolean;
  streamingText?: string;
  streamingThinking?: string;
  streamingReply?: string;
  streamingLive?: boolean;
  proposalContext?: ChatProposalContext;
  designs?: DesignSet[];
  designScope?: DesignScope;
  /** True only for the latest unanswered questions card. */
  questionsInteractive?: boolean;
  onAnswerQuestions?: (answers: string[]) => void | Promise<void>;
  questionsDisabled?: boolean;
}) {
  if (streaming) {
    const thinking = (streamingThinking ?? '').trim();
    const reply = (streamingReply ?? streamingText ?? '').trim();
    if (!thinking && !reply) {
      return (
        <div className="flex w-full justify-start" data-testid="chat-streaming-bubble">
          <ThinkingIndicator />
        </div>
      );
    }
    return (
      <div
        className="flex w-full flex-col gap-3"
        data-testid="chat-streaming-bubble"
      >
        {thinking ? (
          <StreamingThinking text={thinking} streaming={streamingLive} />
        ) : null}
        {reply ? (
          <article
            data-role="agent"
            aria-label="Agent"
            aria-live="polite"
            aria-busy={streamingLive}
            className="w-full min-w-0 font-body text-text-primary"
            data-testid="chat-streaming-reply"
          >
            <div className={AGENT_PROSE_CLASS}>
              <TicketMarkdown mermaidAsCode>{reply}</TicketMarkdown>
            </div>
          </article>
        ) : null}
      </div>
    );
  }

  if (!message) return null;

  const isHuman = message.role === 'human';
  const isSystem = message.role === 'system';
  const attachments =
    message.attachments.length > 0
      ? message.attachments
      : message.attachmentIds.map((id) => ({
          id,
          filename: 'Attachment',
          contentType: 'application/octet-stream',
          sizeBytes: 0,
        }));
  const hasBody = message.body.trim().length > 0;

  return (
    <div
      className={cn(
        'flex w-full flex-col gap-2',
        isHuman ? 'items-end justify-end' : 'items-start justify-start',
      )}
    >
      <article
        data-role={message.role}
        aria-label={roleLabel(message.role)}
        className={cn(
          'font-body text-sm',
          isHuman &&
            'max-w-[85%] rounded-2xl rounded-br-md bg-paper-200 px-3 py-1.5 text-text-primary shadow-sm',
          message.role === 'agent' && 'w-full min-w-0 text-text-primary',
          isSystem &&
            'w-full min-w-0 border-l-2 border-info pl-3 text-text-secondary',
        )}
      >
        {isSystem ? (
          <header className="mb-0.5 font-body text-[11px] font-medium uppercase tracking-wide text-info">
            System
          </header>
        ) : null}
        {hasBody ? (
          isHuman ? (
            <p className="whitespace-pre-wrap leading-relaxed">{message.body}</p>
          ) : (
            <div className={isSystem ? SYSTEM_PROSE_CLASS : AGENT_PROSE_CLASS}>
              <TicketMarkdown>{message.body}</TicketMarkdown>
            </div>
          )
        ) : null}
        <CommentAttachments attachments={attachments} />
        <ActionMetadataChip message={message} />
        {proposalContext && message.role === 'agent'
          ? parseChatProposals(message.actionMetadata).map((proposal) => (
              <ChatProposalCard
                key={proposal.id}
                proposal={proposal}
                messageId={message.id}
                context={proposalContext}
              />
            ))
          : null}
        {message.role === 'agent'
          ? (() => {
              const card = parseChatQuestions(message.actionMetadata);
              if (!card) return null;
              const interactive = questionsInteractive && card.status === 'pending';
              return (
                <div className="mt-3">
                  <QuestionsForm
                    questions={card.questions}
                    copy={CHAT_QUESTIONS_COPY}
                    readOnly={!interactive}
                    statusLabel={
                      interactive ? undefined : questionsStatusLabel(card)
                    }
                    disabled={questionsDisabled}
                    onSubmit={interactive ? onAnswerQuestions : undefined}
                  />
                </div>
              );
            })()
          : null}
      </article>
      {message.role === 'agent'
        ? designs?.map((set) => (
            <div key={set.id} className="w-full">
              <DesignCard design={set} scope={designScope} />
            </div>
          ))
        : null}
    </div>
  );
}

export function ChatMessageList({
  messages,
  thinking,
  streamingAgent,
  proposalContext,
  chatSessionId,
  questionsDisabled = false,
}: {
  messages: ChatMessage[];
  thinking?: boolean;
  streamingAgent?: StreamingAgentState;
  proposalContext?: ChatProposalContext;
  chatSessionId?: string;
  /** Disable the interactive questions card (e.g. while a turn is running). */
  questionsDisabled?: boolean;
}) {
  const { data: designSets } = useDesigns(
    chatSessionId ? { chatSessionId } : undefined,
  );
  const postMessage = usePostChatMessage(chatSessionId ?? '');
  const pendingQuestionsId = latestPendingQuestionsMessageId(messages);
  const parentRef = useRef<HTMLDivElement>(null);
  const streamingRow = streamingAgent ? 1 : 0;
  const rowCount = messages.length + streamingRow;
  const streamScrollKey = [
    streamingAgent?.thinkingText,
    streamingAgent?.replyText,
    streamingAgent?.text,
    streamingAgent?.error,
  ].join('\0');

  const virtualizer = useVirtualizer({
    count: rowCount,
    getScrollElement: () => parentRef.current,
    estimateSize: () => ESTIMATED_ROW_HEIGHT,
    measureElement: (element) => {
      const measured = element.getBoundingClientRect().height;
      // jsdom / pre-layout often reports 0; keep the estimate until real layout exists.
      return measured > 0 ? measured : ESTIMATED_ROW_HEIGHT;
    },
    overscan: 8,
    initialRect: { width: 640, height: 480 },
  });

  useEffect(() => {
    if (rowCount === 0) return;
    virtualizer.scrollToIndex(rowCount - 1, { align: 'end' });
  }, [rowCount, virtualizer, streamScrollKey]);

  return (
    <div className="flex h-full min-h-0 flex-col gap-1.5">
      <div
        ref={parentRef}
        role="log"
        aria-label="Chat transcript"
        data-testid="chat-message-list"
        className="min-h-0 flex-1 overflow-y-auto px-1"
      >
        <div
          className="relative w-full"
          style={{ height: `${virtualizer.getTotalSize()}px` }}
        >
          {virtualizer.getVirtualItems().map((item) => (
            <div
              key={item.key}
              data-index={item.index}
              ref={virtualizer.measureElement}
              className="absolute left-0 top-0 w-full py-3"
              style={{
                transform: `translateY(${item.start}px)`,
              }}
            >
              <div className="mx-auto w-full max-w-[720px]">
                {item.index < messages.length ? (
                  <ChatMessageBubble
                    message={messages[item.index]!}
                    proposalContext={proposalContext}
                    designs={designsForRun(designSets, messages[item.index]?.agentRunId)}
                    designScope={chatSessionId ? { chatSessionId } : undefined}
                    questionsInteractive={
                      messages[item.index]!.id === pendingQuestionsId
                    }
                    questionsDisabled={
                      questionsDisabled || postMessage.isPending
                    }
                    onAnswerQuestions={
                      chatSessionId &&
                      messages[item.index]!.id === pendingQuestionsId
                        ? async (answers) => {
                            const card = parseChatQuestions(
                              messages[item.index]!.actionMetadata,
                            );
                            if (!card) return;
                            const body = formatQuestionAnswers(
                              card.questions,
                              answers,
                            );
                            if (!body.trim()) return;
                            try {
                              await postMessage.mutateAsync({
                                body,
                                answersFor: messages[item.index]!.id,
                                answers,
                              });
                            } catch (err) {
                              throw new Error(parseApiErrorMessage(err));
                            }
                          }
                        : undefined
                    }
                  />
                ) : (
                  <ChatMessageBubble
                    streaming
                    streamingThinking={
                      streamingAgent?.error
                        ? undefined
                        : streamingAgent?.thinkingText
                    }
                    streamingReply={
                      streamingAgent?.error
                        ? streamingAgent.error
                        : (streamingAgent?.replyText ?? streamingAgent?.text)
                    }
                    streamingLive={streamingAgent?.streaming !== false}
                  />
                )}
              </div>
            </div>
          ))}
        </div>
      </div>
      {thinking && !streamingAgent ? (
        <div className="mx-auto w-full max-w-[720px]">
          <ThinkingIndicator />
        </div>
      ) : null}
    </div>
  );
}
