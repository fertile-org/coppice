import { useQueryClient } from '@tanstack/react-query';
import { AlertTriangle, Paperclip, X } from 'lucide-react';
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type FormEvent,
  type KeyboardEvent,
} from 'react';
import { Link, useLocation, useNavigate, useParams } from 'react-router-dom';
import { Button } from '../../components/ui/button';
import { Label } from '../../components/ui/label';
import { Textarea } from '../../components/ui/textarea';
import { parseApiErrorMessage } from '../../lib/api';
import {
  formatFileSize,
  isImageContentType,
} from '../../lib/attachments';
import type { ChatMessage, ChatSession } from '../../lib/schemas/chat';
import { chatUnavailableMessage } from '../tools/connectorCopy';
import { formatRelativeTime } from '../tools/connectorFormat';
import { cn } from '../../lib/utils';
import { useAgents, type Agent } from '../agents/useAgents';
import { useUploadAttachment } from '../tickets/useTicket';
import { ChatMessageList } from './ChatMessageList';
import {
  CHAT_SESSIONS_QUERY_KEY,
  fetchOlderMessages,
  useChatMessages,
  useChatSession,
  useChatSessions,
  useCreateChatSession,
  usePostChatMessage,
  useStopChatSession,
} from './useChat';
import { ChatSessionTokens } from './ChatSessionTokens';
import { useChatRunLiveStream } from './useChatRunLiveStream';
import { chatSessionUsageQueryKey } from './useChatSessionUsage';
import { designsQueryKey } from '../designs/useDesigns';

const CHAT_ATTACHMENT_ACCEPT =
  'image/png,image/jpeg,image/gif,image/webp,text/plain,text/markdown,text/csv,application/json,application/pdf,.md,.csv,.json,.pdf,.txt,.png,.jpg,.jpeg,.gif,.webp';
const MAX_CHAT_ATTACHMENTS = 5;

interface PendingFile {
  key: string;
  file: File;
  previewUrl: string | null;
}

function pendingFileFromFile(file: File): PendingFile {
  return {
    key: `${file.name}-${file.size}-${file.lastModified}-${crypto.randomUUID()}`,
    file,
    previewUrl: isImageContentType(file.type)
      ? URL.createObjectURL(file)
      : null,
  };
}

function chatLabel(session: ChatSession): string {
  const title = session.title?.trim();
  return title ? title : 'New chat';
}

function sessionsForAgent(sessions: ChatSession[], agentId: string): ChatSession[] {
  return sessions
    .filter((session) => session.agentId === agentId)
    .sort((a, b) => b.updatedAt.localeCompare(a.updatedAt));
}

function ChatComposer({
  sessionId,
  agentId,
  awaiting,
  onPosted,
  onStopped,
}: {
  sessionId: string | null;
  agentId: string;
  /** True while a reply is queued or streaming (Send becomes Stop). */
  awaiting?: boolean;
  onPosted: (runId: string, sessionId: string) => void;
  onStopped?: () => void;
}) {
  const postMessage = usePostChatMessage(sessionId ?? '');
  const stopSession = useStopChatSession(sessionId ?? '');
  const createSession = useCreateChatSession();
  const uploadAttachment = useUploadAttachment();
  const fileInputRef = useRef<HTMLInputElement>(null);
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const [body, setBody] = useState('');
  const [pendingFiles, setPendingFiles] = useState<PendingFile[]>([]);
  const [error, setError] = useState<string | null>(null);
  const sending = Boolean(
    postMessage.isPending ||
      uploadAttachment.isPending ||
      createSession.isPending,
  );
  const stopping = stopSession.isPending;
  const showStop = Boolean(awaiting && sessionId);
  const composerLocked = Boolean(awaiting || sending || stopping);
  const canSend = body.trim().length > 0 || pendingFiles.length > 0;

  const pendingFilesRef = useRef(pendingFiles);
  pendingFilesRef.current = pendingFiles;
  const stopReplyRef = useRef<() => void>(() => {});

  useEffect(() => {
    return () => {
      for (const pending of pendingFilesRef.current) {
        if (pending.previewUrl) {
          URL.revokeObjectURL(pending.previewUrl);
        }
      }
    };
  }, []);

  // One row at rest; grow with the draft up to the max-h-36 cap.
  useLayoutEffect(() => {
    const el = inputRef.current;
    if (!el) return;
    el.style.height = 'auto';
    el.style.height = `${el.scrollHeight}px`;
  }, [body]);

  // Textarea is disabled while a reply runs, so Esc has to live on the window.
  useEffect(() => {
    if (!showStop) return;
    function onKeyDown(event: globalThis.KeyboardEvent) {
      if (event.key !== 'Escape') return;
      event.preventDefault();
      stopReplyRef.current();
    }
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [showStop]);

  function addPendingFiles(files: FileList | File[]) {
    const next = Array.from(files).map(pendingFileFromFile);
    if (next.length === 0) return;
    setPendingFiles((current) => {
      const room = MAX_CHAT_ATTACHMENTS - current.length;
      if (room <= 0) return current;
      return [...current, ...next.slice(0, room)];
    });
  }

  function removePendingFile(key: string) {
    setPendingFiles((current) => {
      const removed = current.find((item) => item.key === key);
      if (removed?.previewUrl) {
        URL.revokeObjectURL(removed.previewUrl);
      }
      return current.filter((item) => item.key !== key);
    });
  }

  function clearPendingFiles() {
    setPendingFiles((current) => {
      for (const pending of current) {
        if (pending.previewUrl) {
          URL.revokeObjectURL(pending.previewUrl);
        }
      }
      return [];
    });
    if (fileInputRef.current) fileInputRef.current.value = '';
  }

  async function submitMessage() {
    const trimmed = body.trim();
    if ((!trimmed && pendingFiles.length === 0) || composerLocked || showStop) {
      return;
    }
    setError(null);
    try {
      const attachmentIds: string[] = [];
      for (const pending of pendingFiles) {
        const uploaded = await uploadAttachment.mutateAsync(pending.file);
        attachmentIds.push(uploaded.id);
      }
      let targetId = sessionId;
      const createdNow = !targetId;
      if (!targetId) {
        const created = await createSession.mutateAsync({ agentId });
        targetId = created.id;
      }
      const result = await postMessage.mutateAsync({
        body: trimmed,
        attachmentIds: attachmentIds.length > 0 ? attachmentIds : undefined,
        ...(createdNow ? { sessionId: targetId } : {}),
      });
      setBody('');
      clearPendingFiles();
      onPosted(result.runId, targetId);
    } catch (err) {
      setError(parseApiErrorMessage(err, 'Could not send message.'));
    }
  }

  async function stopReply() {
    if (!sessionId || !showStop || stopping) return;
    setError(null);
    try {
      await stopSession.mutateAsync();
      onStopped?.();
    } catch (err) {
      setError(parseApiErrorMessage(err, 'Could not stop the reply.'));
    }
  }
  stopReplyRef.current = () => {
    void stopReply();
  };

  async function handleSubmit(event: FormEvent) {
    event.preventDefault();
    if (showStop) {
      await stopReply();
      return;
    }
    await submitMessage();
  }

  function handleKeyDown(event: KeyboardEvent<HTMLTextAreaElement>) {
    if (event.key !== 'Enter') return;
    if (event.nativeEvent.isComposing || event.keyCode === 229) return;
    if (event.shiftKey) return;
    if (showStop) return;
    event.preventDefault();
    void submitMessage();
  }

  return (
    <form
      onSubmit={(event) => void handleSubmit(event)}
      className="shrink-0 border-t border-border bg-paper-50/90 px-3 py-2.5"
      data-testid="chat-composer"
    >
      <div className="mx-auto w-full max-w-[720px]">
        {pendingFiles.length > 0 && (
          <ul className="mb-2 flex flex-wrap gap-2">
            {pendingFiles.map((pending) => (
              <li key={pending.key} className="relative">
                {pending.previewUrl ? (
                  <img
                    src={pending.previewUrl}
                    alt={pending.file.name}
                    className="size-14 rounded-md border border-border object-cover"
                  />
                ) : (
                  <div className="flex size-14 flex-col items-center justify-center rounded-md border border-border bg-surface px-1 text-center">
                    <span className="line-clamp-2 font-body text-[10px] leading-tight text-text-secondary">
                      {pending.file.name}
                    </span>
                    <span className="font-body text-[10px] text-text-muted">
                      {formatFileSize(pending.file.size)}
                    </span>
                  </div>
                )}
                <button
                  type="button"
                  onClick={() => removePendingFile(pending.key)}
                  className="absolute -right-1.5 -top-1.5 rounded-full border border-border bg-surface-raised p-0.5 text-text-muted shadow-sm hover:text-text-primary"
                  aria-label={`Remove ${pending.file.name}`}
                  disabled={composerLocked}
                >
                  <X className="size-3" />
                </button>
              </li>
            ))}
          </ul>
        )}

        <div className="flex items-end gap-2">
          <input
            ref={fileInputRef}
            id="chat-composer-files"
            type="file"
            multiple
            accept={CHAT_ATTACHMENT_ACCEPT}
            className="sr-only"
            data-testid="chat-composer-files"
            tabIndex={-1}
            disabled={composerLocked || pendingFiles.length >= MAX_CHAT_ATTACHMENTS}
            onChange={(event) => {
              if (event.target.files) {
                addPendingFiles(event.target.files);
              }
              event.target.value = '';
            }}
          />
          <Button
            type="button"
            variant="secondary"
            className="shrink-0 px-2.5"
            disabled={composerLocked || pendingFiles.length >= MAX_CHAT_ATTACHMENTS}
            aria-label="Attach files"
            onClick={() => fileInputRef.current?.click()}
          >
            <Paperclip className="size-4" />
          </Button>
          <Label htmlFor="chat-composer-input" className="sr-only">
            Message
          </Label>
          <Textarea
            ref={inputRef}
            id="chat-composer-input"
            value={body}
            onChange={(event) => setBody(event.target.value)}
            onKeyDown={handleKeyDown}
            placeholder={`Message the agent… Enter to send · Shift+Enter for a new line · up to ${MAX_CHAT_ATTACHMENTS} files`}
            rows={1}
            disabled={composerLocked}
            className="max-h-36 min-h-[2.75rem] flex-1 resize-none overflow-y-auto border-border bg-surface-raised"
            aria-describedby={showStop ? 'chat-composer-hint' : undefined}
          />
          {showStop ? (
            <Button
              type="submit"
              variant="destructive"
              disabled={stopping}
              loading={stopping}
              className="shrink-0"
              aria-label="Stop reply"
              data-testid="chat-composer-stop"
            >
              {stopping ? 'Stopping…' : 'Stop'}
            </Button>
          ) : (
            <Button
              type="submit"
              disabled={composerLocked || !canSend}
              className="shrink-0"
              data-testid="chat-composer-send"
            >
              {sending ? 'Sending…' : 'Send'}
            </Button>
          )}
        </div>
        {showStop ? (
          <p
            id="chat-composer-hint"
            className="mt-1.5 font-body text-[11px] text-text-muted"
          >
            Esc to stop · reply is running
          </p>
        ) : null}
        {error && (
          <p className="mt-1 font-body text-sm text-danger" role="alert">
            {error}
          </p>
        )}
      </div>
    </form>
  );
}

function ChatTranscript({
  sessionId,
  agent,
  initialRunId,
  onPosted,
}: {
  sessionId: string | null;
  agent: Agent;
  initialRunId?: string | null;
  onPosted: (runId: string, sessionId: string) => void;
}) {
  const { data: session } = useChatSession(sessionId);
  const [activeRunId, setActiveRunId] = useState<string | null>(initialRunId ?? null);
  const awaiting = Boolean(activeRunId) || Boolean(session?.hasActiveRun);

  // Poll the transcript only while a reply is pending and its live stream is
  // not connected; an open stream already shows the reply as it arrives.
  const pollRef = useRef({ awaiting, liveOpen: false });
  pollRef.current.awaiting = awaiting;
  const {
    data: page,
    refetch,
    isLoading: messagesLoading,
    isFetched,
  } = useChatMessages(sessionId, {
    refetchInterval: () =>
      pollRef.current.awaiting && !pollRef.current.liveOpen ? 1500 : false,
  });
  const [older, setOlder] = useState<{
    sessionId: string | null;
    messages: ChatMessage[];
    beforeSeq: number | null;
  }>({ sessionId: null, messages: [], beforeSeq: null });
  const [loadingOlder, setLoadingOlder] = useState(false);
  const olderForSession = older.sessionId === sessionId ? older : null;
  const messages = useMemo(() => {
    const newest = page?.messages ?? [];
    const earlier = olderForSession?.messages ?? [];
    if (earlier.length === 0) return newest;
    const ids = new Set(newest.map((message) => message.id));
    return [...earlier.filter((message) => !ids.has(message.id)), ...newest];
  }, [page?.messages, olderForSession?.messages]);
  const nextOlderSeq = olderForSession
    ? olderForSession.beforeSeq
    : (page?.olderBeforeSeq ?? null);

  async function loadOlder() {
    if (!sessionId || nextOlderSeq === null) return;
    setLoadingOlder(true);
    try {
      const earlier = await fetchOlderMessages(sessionId, nextOlderSeq);
      setOlder({
        sessionId,
        messages: [...earlier.messages, ...(olderForSession?.messages ?? [])],
        beforeSeq: earlier.olderBeforeSeq ?? null,
      });
    } finally {
      setLoadingOlder(false);
    }
  }

  useEffect(() => {
    if (activeRunId) return;
    if (session?.hasActiveRun && session.activeRunId) {
      setActiveRunId(session.activeRunId);
    }
  }, [activeRunId, session?.hasActiveRun, session?.activeRunId]);

  const chatUnavailable = chatUnavailableMessage(agent.connector);
  const queryClient = useQueryClient();
  const navigate = useNavigate();

  const onLiveFinished = useCallback(() => {
    setActiveRunId(null);
    void refetch();
    void queryClient.invalidateQueries({ queryKey: CHAT_SESSIONS_QUERY_KEY });
    if (sessionId) {
      void queryClient.invalidateQueries({ queryKey: chatSessionUsageQueryKey(sessionId) });
      void queryClient.invalidateQueries({
        queryKey: designsQueryKey({ chatSessionId: sessionId }),
      });
    }
  }, [queryClient, refetch, sessionId]);

  const live = useChatRunLiveStream(activeRunId, { onFinished: onLiveFinished });
  pollRef.current.liveOpen = live.connection === 'open';
  const streamingAgent = activeRunId
    ? {
        runId: activeRunId,
        thinkingText: live.thinkingText,
        replyText: live.replyText,
        streaming: !live.finished,
        error: live.error,
      }
    : undefined;

  const readOnly = session?.status === 'archived' || session?.status === 'cutoff';
  const showEmpty =
    !chatUnavailable &&
    !readOnly &&
    !awaiting &&
    messages.length === 0 &&
    (!sessionId || (isFetched && !messagesLoading));

  return (
    <div
      className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-xl border border-border bg-surface-raised shadow-sm"
      data-testid="chat-session-pane"
    >
      <header
        className="flex shrink-0 flex-wrap items-center justify-between gap-3 border-b border-border bg-paper-50/80 px-4 py-2"
        data-testid="chat-session-header"
      >
        <div className="flex min-w-0 flex-1 items-baseline gap-2">
          <h2
            className="min-w-0 truncate font-display text-base font-semibold text-text-primary"
            title={agent.name}
          >
            {agent.name}
          </h2>
          {agent.role ? (
            <span className="shrink-0 font-body text-xs text-text-secondary">{agent.role}</span>
          ) : null}
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {sessionId ? <ChatSessionTokens sessionId={sessionId} /> : null}
          {sessionId && !chatUnavailable ? (
            <Button
              type="button"
              variant="secondary"
              size="sm"
              title={`New chat with ${agent.name}`}
              aria-label={`New chat with ${agent.name}`}
              onClick={() => navigate(`/chat/new/${agent.id}`)}
            >
              New chat
            </Button>
          ) : null}
        </div>
      </header>

      <div className="flex min-h-0 flex-1 flex-col gap-2 bg-paper-100/40 px-3 py-2">
        {showEmpty ? (
          <p
            className="m-auto max-w-sm px-4 text-center font-body text-sm text-text-secondary"
            data-testid="chat-empty-state"
          >
            Say hi to {agent.name}. They can see all your projects.
          </p>
        ) : (
          <>
          {nextOlderSeq !== null && (
            <Button
              type="button"
              variant="secondary"
              onClick={() => void loadOlder()}
              disabled={loadingOlder}
              className="self-center"
            >
              {loadingOlder ? 'Loading…' : 'Load earlier messages'}
            </Button>
          )}
          <ChatMessageList
            messages={messages}
            thinking={awaiting && !activeRunId}
            streamingAgent={streamingAgent}
            chatSessionId={session?.id}
            questionsDisabled={awaiting || session?.status !== 'active'}
            proposalContext={
              session
                ? {
                    sessionId: session.id,
                    boardId: session.boardId,
                    readOnly: session.status !== 'active',
                  }
                : undefined
            }
          />
          </>
        )}
      </div>

      {session?.status === 'archived' ? (
        <p className="shrink-0 border-t border-border bg-paper-50/90 px-4 py-3 font-body text-sm text-text-secondary">
          This session is archived. History stays readable.
        </p>
      ) : chatUnavailable ? (
        <p
          className="flex shrink-0 items-center gap-2 border-t border-warning-muted bg-warning-muted/40 px-4 py-1.5 font-body text-xs text-text-primary"
          role="status"
        >
          <AlertTriangle className="size-3.5 shrink-0 text-warning" aria-hidden="true" />
          {chatUnavailable}
        </p>
      ) : (
        <ChatComposer
          sessionId={sessionId}
          agentId={agent.id}
          awaiting={awaiting}
          onPosted={(runId, nextSessionId) => {
            if (sessionId && nextSessionId === sessionId) {
              setActiveRunId(runId);
            }
            onPosted(runId, nextSessionId);
          }}
          onStopped={() => {
            setActiveRunId(null);
            void refetch();
          }}
        />
      )}
    </div>
  );
}

function agentInitials(name: string): string {
  const words = name.trim().split(/\s+/).filter(Boolean);
  const letters = words.length > 1 ? words[0]![0]! + words[1]![0]! : name.slice(0, 2);
  return letters.toUpperCase();
}

function AgentAvatar({ name, muted }: { name: string; muted?: boolean }) {
  return (
    <span
      aria-hidden
      className={cn(
        'flex size-9 shrink-0 items-center justify-center rounded-full font-body text-xs font-semibold',
        muted ? 'bg-paper-100 text-text-muted' : 'bg-accent-muted text-accent',
      )}
    >
      {agentInitials(name)}
    </span>
  );
}

function sessionPreview(session: ChatSession): string {
  const preview = session.lastMessagePreview.trim();
  return preview || chatLabel(session);
}

function AgentRow({
  agent,
  sessions,
  drafting,
  openSessionId,
}: {
  agent: Agent;
  sessions: ChatSession[];
  drafting: boolean;
  openSessionId?: string;
}) {
  const unavailable = chatUnavailableMessage(agent.connector);
  const latest = sessions[0];
  const active =
    drafting ||
    sessions.some((session) => session.id === openSessionId);
  // Only the open agent lists its chats, and only when there is a choice.
  const expanded = active && (sessions.length > 1 || (drafting && sessions.length > 0));
  const href = latest ? `/chat/${latest.id}` : `/chat/new/${agent.id}`;
  const replying = sessions.some((session) => session.hasActiveRun);
  const lastAt = latest?.lastMessageAt ?? null;

  if (unavailable) {
    return (
      <li
        className="flex gap-3 px-3 py-3 opacity-60"
        data-testid="chat-agent-unavailable"
        aria-disabled="true"
      >
        <AgentAvatar name={agent.name} muted />
        <div className="min-w-0">
          <div className="font-body text-sm font-medium text-text-muted">{agent.name}</div>
          {agent.role ? (
            <div className="mt-0.5 font-body text-xs text-text-muted">{agent.role}</div>
          ) : null}
          <p
            className="mt-1 font-body text-xs text-text-muted"
            data-testid="chat-unavailable"
          >
            {unavailable}
          </p>
        </div>
      </li>
    );
  }

  return (
    <li data-testid="chat-agent-row">
      <Link
        to={href}
        className={cn(
          'flex gap-3 px-3 py-3 transition-colors duration-fast',
          active ? 'bg-accent-muted/60' : 'hover:bg-paper-100',
        )}
        aria-current={active ? 'page' : undefined}
      >
        <AgentAvatar name={agent.name} />
        <div className="min-w-0 flex-1">
          <div className="flex items-baseline gap-2">
            <span className="truncate font-body text-sm font-medium text-text-primary">
              {agent.name}
            </span>
            {replying ? (
              <span className="shrink-0 font-body text-xs text-moss-700" data-testid="chat-session-active">
                Replying…
              </span>
            ) : lastAt ? (
              <span className="ml-auto shrink-0 font-body text-[11px] text-text-muted">
                {formatRelativeTime(lastAt)}
              </span>
            ) : null}
          </div>
          {agent.role ? (
            <div className="mt-0.5 truncate font-body text-xs text-text-secondary">
              {agent.role}
            </div>
          ) : null}
          {!expanded ? (
            <p className="mt-0.5 truncate font-body text-xs text-text-muted">
              {latest ? sessionPreview(latest) : drafting ? 'New chat' : 'No messages yet'}
            </p>
          ) : null}
        </div>
      </Link>
      {expanded ? (
        <ul className="space-y-0.5 pb-2 pl-14 pr-3" aria-label={`Chats with ${agent.name}`}>
          {drafting ? (
            <li>
              <Link
                to={`/chat/new/${agent.id}`}
                className="block truncate rounded-md bg-accent-muted px-2 py-1 font-body text-xs text-accent"
                aria-current="page"
              >
                New chat
              </Link>
            </li>
          ) : null}
          {sessions.map((session) => (
            <li key={session.id}>
              <Link
                to={`/chat/${session.id}`}
                className={cn(
                  'block truncate rounded-md px-2 py-1 font-body text-xs',
                  session.id === openSessionId
                    ? 'bg-accent-muted text-accent'
                    : 'text-text-secondary hover:bg-paper-100 hover:text-text-primary',
                )}
                aria-current={session.id === openSessionId ? 'page' : undefined}
              >
                {chatLabel(session)}
              </Link>
            </li>
          ))}
        </ul>
      ) : null}
    </li>
  );
}

/** Where /chat lands: the newest chat, or a new one with the first agent. */
function defaultChatPath(
  sessions: ChatSession[],
  agents: Agent[],
): string | null {
  const available = agents.filter(
    (agent) => agent.enabled && !chatUnavailableMessage(agent.connector),
  );
  const ids = new Set(available.map((agent) => agent.id));
  const newest = sessions
    .filter((session) => ids.has(session.agentId))
    .sort((a, b) => b.updatedAt.localeCompare(a.updatedAt))[0];
  if (newest) return `/chat/${newest.id}`;
  const first = [...available].sort((a, b) => a.name.localeCompare(b.name))[0];
  return first ? `/chat/new/${first.id}` : null;
}

export function ChatPage() {
  const { sessionId, agentId: draftAgentId } = useParams<{
    sessionId?: string;
    agentId?: string;
  }>();
  const navigate = useNavigate();
  const location = useLocation();
  const { data: agents = [], isLoading: agentsLoading } = useAgents();
  const { data: sessions = [], isLoading } = useChatSessions();
  const seededRunId =
    (location.state as { runId?: string } | null)?.runId ?? null;

  // Most recently chatted agent first, like a chat app; agents with no chats follow by name.
  const enabledAgents = useMemo(() => {
    const lastChatAt = new Map<string, string>();
    for (const session of sessions) {
      const seen = lastChatAt.get(session.agentId);
      if (!seen || session.updatedAt > seen) lastChatAt.set(session.agentId, session.updatedAt);
    }
    return agents
      .filter((agent) => agent.enabled)
      .sort((a, b) => {
        const byChat = (lastChatAt.get(b.id) ?? '').localeCompare(lastChatAt.get(a.id) ?? '');
        return byChat !== 0 ? byChat : a.name.localeCompare(b.name);
      });
  }, [agents, sessions]);

  const openSession = sessions.find((session) => session.id === sessionId);
  const selectedAgentId = draftAgentId ?? openSession?.agentId;
  const selectedAgent = agents.find((agent) => agent.id === selectedAgentId);

  // A bare /chat opens something instead of an empty pane.
  const landing =
    !sessionId && !draftAgentId && !isLoading && !agentsLoading
      ? defaultChatPath(sessions, agents)
      : null;
  useEffect(() => {
    if (landing) navigate(landing, { replace: true });
  }, [landing, navigate]);

  return (
    <div className="flex min-h-0 flex-1 flex-col" data-testid="chat-page">
      <div
        className="grid min-h-0 flex-1 gap-4 overflow-hidden lg:grid-cols-[240px_minmax(0,1fr)]"
        data-testid="chat-layout-grid"
      >
        <aside
          className="flex min-h-0 flex-col overflow-hidden rounded-xl border border-border bg-surface-raised shadow-sm lg:h-full lg:max-h-full lg:self-stretch"
          aria-label="Agents"
          data-testid="chat-session-list"
        >
          <div className="shrink-0 border-b border-border bg-paper-50/80 px-4 py-2">
            <h2 className="font-display text-base font-semibold text-text-primary">Agents</h2>
          </div>
          {isLoading ? (
            <p className="px-4 py-3 font-body text-sm text-text-muted">Loading chats…</p>
          ) : null}
          {!agentsLoading && enabledAgents.length === 0 ? (
            <p className="px-4 py-3 font-body text-sm text-text-secondary">
              No agents yet. <Link to="/agents" className="text-accent underline">Add one</Link> to start chatting.
            </p>
          ) : null}
          <ul className="min-h-0 flex-1 divide-y divide-border overflow-y-auto">
            {enabledAgents.map((agent) => (
              <AgentRow
                key={agent.id}
                agent={agent}
                sessions={sessionsForAgent(sessions, agent.id)}
                drafting={draftAgentId === agent.id}
                openSessionId={sessionId}
              />
            ))}
          </ul>
        </aside>

        <section className="flex min-h-0 min-w-0 flex-col overflow-hidden lg:h-full">
          {selectedAgent ? (
            <ChatTranscript
              key={sessionId ?? `new-${selectedAgent.id}`}
              sessionId={sessionId ?? null}
              agent={selectedAgent}
              initialRunId={seededRunId}
              onPosted={(runId, nextSessionId) => {
                if (!sessionId || nextSessionId !== sessionId) {
                  navigate(`/chat/${nextSessionId}`, { state: { runId } });
                }
              }}
            />
          ) : null}
        </section>
      </div>
    </div>
  );
}
