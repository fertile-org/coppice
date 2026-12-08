import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { z } from 'zod';
import { Button } from '../../components/ui/button';
import { ApiError, apiFetch } from '../../lib/api';
import { isDesktopShell } from '../../lib/desktop';
import { chatMessagesQueryKey } from '../chat/useChat';

const TAKEOVER_KEY = 'coppice.browserSignInTakeover';

export async function notifyBrowserHandBack(
  url: string | null | undefined,
): Promise<{ matched: number; pending: number }> {
  if (!url || url === 'about:blank') return { matched: 0, pending: 0 };
  const response = await apiFetch('/api/browser-sign-ins/hand-back', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ url }),
  });
  return z
    .object({ matched: z.number(), pending: z.number().optional() })
    .transform((body) => ({ matched: body.matched, pending: body.pending ?? 0 }))
    .parse(await response.json());
}

export function rememberSignInTakeover(requestId: string) {
  sessionStorage.setItem(TAKEOVER_KEY, requestId);
}

export function signInTakeoverOwnedBy(requestId: string): boolean {
  return sessionStorage.getItem(TAKEOVER_KEY) === requestId;
}

export function clearSignInTakeover(requestId: string) {
  if (signInTakeoverOwnedBy(requestId)) sessionStorage.removeItem(TAKEOVER_KEY);
}

export function BrowserSignInCard({
  id,
  summary,
  reason,
  url,
  tabId,
  status,
  sessionId,
  ticketId,
}: {
  id: string;
  summary: string;
  reason?: string;
  url?: string | null;
  tabId?: string | null;
  status: 'pending' | 'running' | 'executed' | 'rejected';
  sessionId?: string;
  ticketId?: string;
}) {
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [closed, setClosed] = useState<string | null>(null);

  if (closed === '') return null;
  if (closed) {
    return (
      <p className="mt-2 font-body text-sm text-text-secondary" data-testid="browser-sign-in-closed">
        {closed}
      </p>
    );
  }
  if (status === 'executed') {
    return (
      <p className="mt-2 font-body text-sm text-text-secondary" data-testid="browser-sign-in-done">
        Signed in. Continuing.
      </p>
    );
  }
  if (status === 'running') {
    return (
      <p className="mt-2 font-body text-sm text-text-secondary" data-testid="browser-sign-in-waiting">
        Signed in. Waiting for the current run to finish.
      </p>
    );
  }
  if (status === 'rejected') {
    return (
      <div className="mt-2" data-testid="browser-sign-in-closed">
        <p className="font-body text-sm text-text-secondary">{summary || 'Sign-in cancelled.'}</p>
        <Button
          type="button"
          variant="secondary"
          className="mt-2"
          disabled={busy}
          onClick={() => void dismissFailed()}
        >
          Dismiss
        </Button>
      </div>
    );
  }

  async function dismissFailed() {
    setBusy(true);
    setError(null);
    try {
      await apiFetch(`/api/browser-sign-ins/${id}/dismiss`, { method: 'POST' });
      setClosed('');
      if (sessionId) {
        await queryClient.invalidateQueries({ queryKey: chatMessagesQueryKey(sessionId) });
      }
      if (ticketId) {
        await queryClient.invalidateQueries({ queryKey: ['browser-sign-ins', ticketId] });
      }
    } catch {
      setError('Could not dismiss. Try again.');
    } finally {
      setBusy(false);
    }
  }

  async function settle(path: 'done' | 'cancel') {
    setBusy(true);
    setError(null);
    try {
      if (path === 'done' && isDesktopShell() && window.coppiceDesktop?.agentBrowser) {
        await window.coppiceDesktop.agentBrowser.handBack();
        clearSignInTakeover(id);
      }
      if (path === 'cancel' && signInTakeoverOwnedBy(id) && window.coppiceDesktop?.agentBrowser) {
        await window.coppiceDesktop.agentBrowser.handBack();
        clearSignInTakeover(id);
      }
      await apiFetch(`/api/browser-sign-ins/${id}/${path}`, { method: 'POST' });
      if (sessionId) {
        await queryClient.invalidateQueries({ queryKey: chatMessagesQueryKey(sessionId) });
      }
      if (ticketId) {
        await queryClient.invalidateQueries({ queryKey: ['browser-sign-ins', ticketId] });
      }
      await queryClient.invalidateQueries({ queryKey: ['tickets'] });
    } catch (err) {
      if (err instanceof ApiError && err.status === 404) {
        let state = 'handled';
        try {
          state = String(JSON.parse(err.body).state ?? 'handled');
        } catch {
          state = 'handled';
        }
        setClosed(
          state === 'expired'
            ? 'Sign-in expired. Ask the agent in a comment to request the sign-in again.'
            : 'This sign-in was already handled.',
        );
        if (sessionId) {
          await queryClient.invalidateQueries({ queryKey: chatMessagesQueryKey(sessionId) });
        }
        if (ticketId) {
          await queryClient.invalidateQueries({ queryKey: ['browser-sign-ins', ticketId] });
        }
        return;
      }
      setError(path === 'done' ? 'Could not continue. Try again.' : 'Could not cancel. Try again.');
    } finally {
      setBusy(false);
    }
  }

  return (
    <section
      className="mt-2 rounded-lg border border-border bg-paper-50 px-3 py-3"
      data-testid="browser-sign-in"
      data-status="pending"
    >
      <p className="font-body text-sm font-semibold text-text-primary">{summary}</p>
      {reason ? <p className="mt-1 font-body text-sm text-text-secondary">{reason}</p> : null}
      <div className="mt-3 flex flex-wrap gap-2">
        <Button
          type="button"
          variant="secondary"
          disabled={busy || (!tabId && !url)}
          onClick={() => {
            const params = new URLSearchParams();
            if (tabId) params.set('tab', tabId);
            if (url) params.set('url', url);
            params.set('signIn', id);
            navigate(`/browser?${params.toString()}`);
          }}
        >
          Open browser
        </Button>
        <Button type="button" disabled={busy} onClick={() => void settle('done')}>
          Done
        </Button>
        <Button
          type="button"
          variant="secondary"
          disabled={busy}
          onClick={() => void settle('cancel')}
        >
          Cancel
        </Button>
      </div>
      {error ? <p className="mt-2 font-body text-sm text-danger">{error}</p> : null}
    </section>
  );
}

const ticketSignInSchema = z.object({
  id: z.string(),
  host: z.string(),
  url: z.string(),
  tabId: z.string().nullish(),
  reason: z.string(),
  summary: z.string(),
  status: z.string(),
  failureNote: z.string().nullish(),
});

function ticketCardStatus(status: string): 'pending' | 'running' | 'rejected' {
  if (status === 'ready' || status === 'dispatching') return 'running';
  if (status === 'failed' || status === 'cancelled' || status === 'expired') return 'rejected';
  return 'pending';
}

export function TicketBrowserSignIns({ ticketId }: { ticketId: string }) {
  const query = useQuery({
    queryKey: ['browser-sign-ins', ticketId],
    queryFn: async () => {
      const response = await apiFetch(`/api/tickets/${ticketId}/browser-sign-ins`);
      return z.array(ticketSignInSchema).parse(await response.json());
    },
  });
  const cards = query.data ?? [];
  if (cards.length === 0) return null;
  return (
    <div className="mb-4">
      {cards.map((card) => (
        <BrowserSignInCard
          key={card.id}
          id={card.id}
          summary={card.failureNote || card.summary}
          reason={card.reason}
          url={card.url}
          tabId={card.tabId}
          status={ticketCardStatus(card.status)}
          ticketId={ticketId}
        />
      ))}
    </div>
  );
}
