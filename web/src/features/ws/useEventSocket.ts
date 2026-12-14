import { useEffect, useRef } from 'react';
import { queryClient } from '../../lib/query-client';
import {
  patchAgentRunStatusInCache,
} from '../tickets/useAgentRuns';
import type { RunStatus } from '../../lib/schemas/agentRun';
import { designsQueryKey } from '../designs/useDesigns';
import { NOTIFICATIONS_QUERY_KEY } from '../notifications/useNotifications';
import { COMPACTION_STATUS_QUERY_KEY } from '../knowledge/useCompaction';
import { runUsageQueryKey } from '../runs/useRunUsage';
import { TICKET_USAGE_KEY } from '../tickets/useTicketUsage';
import { gitInfoQueryKey } from '../tickets/useTicket';
import { CHAT_SESSIONS_QUERY_KEY } from '../chat/useChat';
import { setEventSocketOpen } from './socketState';

export interface AgentRunStartedPayload {
  type: 'agent_run.started';
  run_id: string;
  ticket_id?: string;
  chat_session_id?: string;
  agent_id: string;
  status: string;
}

export interface AgentRunFinishedPayload {
  type: 'agent_run.finished';
  run_id: string;
  ticket_id: string;
  agent_id: string;
  status: string;
  error_message?: string | null;
  agent_name?: string | null;
  ticket_title?: string | null;
  ticket_status?: string | null;
  /** Display outcome; `blocked` + `blocked_by_error` is `"failed"`. */
  outcome?: string | null;
}

interface EventSocketListener {
  onRunStarted?: (payload: AgentRunStartedPayload) => void;
  onRunFinished?: (payload: AgentRunFinishedPayload) => void;
}

const listeners = new Set<EventSocketListener>();
let socket: WebSocket | null = null;
let subscriberCount = 0;
let reconnectTimer: number | null = null;
let reconnectAttempt = 0;
const RECONNECT_BASE_DELAY_MS = 1000;
const RECONNECT_MAX_DELAY_MS = 30000;

function dispatchMessage(raw: string) {
  const msg = JSON.parse(raw) as { type?: string; ticket_id?: string };

  if (msg.type === 'agent_run.started') {
    const payload = msg as AgentRunStartedPayload;
    if (payload.ticket_id) {
      patchAgentRunStatusInCache(
        queryClient,
        payload.ticket_id,
        payload.run_id,
        payload.status as RunStatus,
      );
      void queryClient.invalidateQueries({
        queryKey: ['agent-runs', payload.ticket_id],
      });
      void queryClient.invalidateQueries({
        queryKey: ['ticket', payload.ticket_id],
      });
      // The popup's footer depends on whether a plan run is active.
      void queryClient.invalidateQueries({
        queryKey: designsQueryKey(payload.ticket_id),
      });
      void queryClient.invalidateQueries({ queryKey: ['tickets'] });
    }
    if (payload.chat_session_id) {
      void queryClient.invalidateQueries({ queryKey: CHAT_SESSIONS_QUERY_KEY });
      void queryClient.invalidateQueries({
        queryKey: [...CHAT_SESSIONS_QUERY_KEY, 'detail', payload.chat_session_id],
      });
    }
    for (const listener of listeners) {
      listener.onRunStarted?.(payload);
    }
  }

  if (msg.type === 'agent_run.finished') {
    const payload = msg as AgentRunFinishedPayload;
    patchAgentRunStatusInCache(
      queryClient,
      payload.ticket_id,
      payload.run_id,
      payload.status as RunStatus,
    );
    void queryClient.invalidateQueries({
      queryKey: ['agent-runs', payload.ticket_id],
    });
    // The ticket's hasActiveRun gates Run Agent; a run can end without a
    // ticket.updated (worker failure), so refresh it here too.
    void queryClient.invalidateQueries({
      queryKey: ['ticket', payload.ticket_id],
    });
    // A run can publish design options, so the card and footer follow it.
    void queryClient.invalidateQueries({
      queryKey: designsQueryKey(payload.ticket_id),
    });
    void queryClient.invalidateQueries({ queryKey: ['tickets'] });
    // A stopped run publishes the finish before its worker saves the final
    // snapshot; `usage.updated` covers that case. Every ticket's usage, not
    // just this one: a parent's total includes its subtickets' runs.
    void queryClient.invalidateQueries({ queryKey: TICKET_USAGE_KEY });
    void queryClient.invalidateQueries({
      queryKey: runUsageQueryKey(payload.run_id),
    });
    for (const listener of listeners) {
      listener.onRunFinished?.(payload);
    }
  }

  if (msg.type === 'usage.updated') {
    const payload = msg as { ticket_id?: string; run_id?: string };
    // Every ticket's usage: a parent's total includes this run too.
    if (payload.ticket_id) {
      void queryClient.invalidateQueries({ queryKey: TICKET_USAGE_KEY });
    }
    if (payload.run_id) {
      void queryClient.invalidateQueries({
        queryKey: runUsageQueryKey(payload.run_id),
      });
    }
  }

  if (msg.type === 'ticket.updated') {
    void queryClient.invalidateQueries({ queryKey: ['tickets'] });
    if (msg.ticket_id) {
      void queryClient.invalidateQueries({
        queryKey: ['ticket', msg.ticket_id],
      });
      // A status change often comes with a run queued for the ticket.
      void queryClient.invalidateQueries({
        queryKey: ['agent-runs', msg.ticket_id],
      });
      // Approve, Ask for changes and a pick all change what the popup offers.
      void queryClient.invalidateQueries({
        queryKey: designsQueryKey(msg.ticket_id),
      });
      // A merge, push or recheck changes the panel's git state too.
      void queryClient.invalidateQueries({
        queryKey: gitInfoQueryKey(msg.ticket_id),
      });
      void queryClient.invalidateQueries({
        queryKey: ['browser-sign-ins', msg.ticket_id],
      });
    }
  }

  if (msg.type === 'comment.created' && msg.ticket_id) {
    void queryClient.invalidateQueries({
      queryKey: ['comments', msg.ticket_id],
    });
    void queryClient.invalidateQueries({
      queryKey: ['browser-sign-ins', msg.ticket_id],
    });
  }

  if (msg.type === 'notification.changed') {
    void queryClient.invalidateQueries({
      queryKey: NOTIFICATIONS_QUERY_KEY,
    });
    void queryClient.invalidateQueries({
      queryKey: COMPACTION_STATUS_QUERY_KEY,
    });
  }

  // The server dropped events for this socket (its broadcast receiver lagged).
  // Only the families those events drive can be stale, so refetch those
  // instead of the whole cache.
  if (msg.type === 'resync') {
    invalidateEventFamilies();
  }
}

/** Every query an app event can change: tickets, runs, usage, comments, designs, notifications. */
export const EVENT_QUERY_FAMILIES = [
  ['tickets'],
  ['ticket'],
  ['agent-runs'],
  ['ticket-usage'],
  ['agent-run-usage'],
  ['comments'],
  ['designs'],
  NOTIFICATIONS_QUERY_KEY,
  COMPACTION_STATUS_QUERY_KEY,
] as const;

function invalidateEventFamilies() {
  for (const queryKey of EVENT_QUERY_FAMILIES) {
    void queryClient.invalidateQueries({ queryKey: [...queryKey] });
  }
}

export function dispatchMessageForTest(raw: string) {
  dispatchMessage(raw);
}

function invalidateRealtimeQueries() {
  void queryClient.invalidateQueries({ queryKey: ['agent-runs'] });
  void queryClient.invalidateQueries({ queryKey: ['tickets'] });
  void queryClient.invalidateQueries({ queryKey: NOTIFICATIONS_QUERY_KEY });
}

function nextReconnectDelayMs() {
  const delay = Math.min(
    RECONNECT_MAX_DELAY_MS,
    RECONNECT_BASE_DELAY_MS * 2 ** reconnectAttempt,
  );
  reconnectAttempt += 1;
  return delay;
}

function scheduleReconnect() {
  if (reconnectTimer || subscriberCount === 0) return;
  reconnectTimer = window.setTimeout(() => {
    reconnectTimer = null;
    connectSocket();
  }, nextReconnectDelayMs());
}

function connectSocket() {
  if (socket || subscriberCount === 0) return;

  const protocol = window.location.protocol === 'https:' ? 'wss' : 'ws';
  socket = new WebSocket(`${protocol}://${window.location.host}/ws/events`);

  socket.onmessage = (event) => {
    dispatchMessage(event.data as string);
  };

  socket.onopen = () => {
    setEventSocketOpen(true);
    reconnectAttempt = 0;
    invalidateRealtimeQueries();
  };

  socket.onclose = () => {
    setEventSocketOpen(false);
    socket = null;
    scheduleReconnect();
  };

  socket.onerror = () => {
    socket?.close();
  };
}

function disconnectSocket() {
  if (reconnectTimer) {
    window.clearTimeout(reconnectTimer);
    reconnectTimer = null;
  }
  socket?.close();
  setEventSocketOpen(false);
  socket = null;
}

function handleVisibilityChange() {
  if (document.visibilityState !== 'visible' || subscriberCount === 0) return;
  invalidateRealtimeQueries();
  if (reconnectTimer) {
    window.clearTimeout(reconnectTimer);
    reconnectTimer = null;
  }
  if (!socket) {
    connectSocket();
  }
}

export function useEventSocket(opts: {
  enabled: boolean;
  onRunStarted?: (payload: AgentRunStartedPayload) => void;
  onRunFinished?: (payload: AgentRunFinishedPayload) => void;
}) {
  const { enabled, onRunStarted, onRunFinished } = opts;
  const listenerRef = useRef<EventSocketListener>({});

  useEffect(() => {
    listenerRef.current.onRunStarted = onRunStarted;
    listenerRef.current.onRunFinished = onRunFinished;
  }, [onRunStarted, onRunFinished]);

  useEffect(() => {
    if (!enabled) return;

    const listener = listenerRef.current;
    const wasIdle = subscriberCount === 0;
    listeners.add(listener);
    subscriberCount += 1;
    if (wasIdle) {
      document.addEventListener('visibilitychange', handleVisibilityChange);
    }
    connectSocket();

    return () => {
      listeners.delete(listener);
      subscriberCount -= 1;
      if (subscriberCount === 0) {
        document.removeEventListener('visibilitychange', handleVisibilityChange);
        reconnectAttempt = 0;
        disconnectSocket();
      }
    };
  }, [enabled]);
}

export function resetEventSocketForTest() {
  listeners.clear();
  subscriberCount = 0;
  reconnectAttempt = 0;
  document.removeEventListener('visibilitychange', handleVisibilityChange);
  disconnectSocket();
}
