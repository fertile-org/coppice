import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { z } from 'zod';
import { Button } from '../../components/ui/button';
import { ApiError, apiFetch } from '../../lib/api';
import { isDesktopShell } from '../../lib/desktop';
import { CHAT_SESSIONS_QUERY_KEY, chatMessagesQueryKey } from '../chat/useChat';
import { signInUrlWasRedacted, stillOnSignInPage } from './signInUrl';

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

export async function refreshAfterSignIn(
  queryClient: {
    invalidateQueries: (filters: { queryKey: readonly unknown[] }) => Promise<unknown>;
  },
  sessionId?: string,
  ticketId?: string,
) {
  await queryClient.invalidateQueries({ queryKey: CHAT_SESSIONS_QUERY_KEY });
  if (sessionId) {
    await queryClient.invalidateQueries({
      queryKey: [...CHAT_SESSIONS_QUERY_KEY, 'detail', sessionId],
    });
    await queryClient.invalidateQueries({ queryKey: chatMessagesQueryKey(sessionId) });
  }
  if (ticketId) {
    await queryClient.invalidateQueries({ queryKey: ['browser-sign-ins', ticketId] });
  }
  await queryClient.invalidateQueries({ queryKey: ['tickets'] });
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
  const [confirmLogin, setConfirmLogin] = useState(false);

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
      await refreshAfterSignIn(queryClient, sessionId, ticketId);
    } catch {
      setError('Could not dismiss. Try again.');
    } finally {
      setBusy(false);
    }
  }

  async function currentAgentUrl(): Promise<string | null> {
    const browser = window.coppiceDesktop?.agentBrowser;
    if (!browser) return null;
    try {
      const state = await browser.getState();
      const active =
        state.tabs.find((tab) => tab.id === state.activeTabId) ?? state.tabs[0];
      return active?.url ?? null;
    } catch {
      return null;
    }
  }

  async function settle(path: 'done' | 'cancel', confirmed = false) {
    setBusy(true);
    setError(null);
    try {
      if (
        path === 'done' &&
        !confirmed &&
        isDesktopShell() &&
        window.coppiceDesktop?.agentBrowser
      ) {
        const current = await currentAgentUrl();
        if (stillOnSignInPage(current, url)) {
          setConfirmLogin(true);
          setBusy(false);
          return;
        }
      }
      if (path === 'done' && isDesktopShell() && window.coppiceDesktop?.agentBrowser) {
        await window.coppiceDesktop.agentBrowser.handBack();
        clearSignInTakeover(id);
      }
      if (path === 'cancel' && signInTakeoverOwnedBy(id) && window.coppiceDesktop?.agentBrowser) {
        await window.coppiceDesktop.agentBrowser.handBack();
        clearSignInTakeover(id);
      }
      await apiFetch(`/api/browser-sign-ins/${id}/${path}`, { method: 'POST' });
      setConfirmLogin(false);
      await refreshAfterSignIn(queryClient, sessionId, ticketId);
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
        await refreshAfterSignIn(queryClient, sessionId, ticketId);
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
      {signInUrlWasRedacted(url) ? (
        <p className="mt-1 font-body text-sm text-text-secondary">
          Coppice removed part of this link for privacy. After you sign in, you may need to find the page again.
        </p>
      ) : null}
      {confirmLogin ? (
        <div className="mt-3" data-testid="browser-sign-in-confirm">
          <p className="font-body text-sm text-text-primary">
            It looks like you're still on the sign-in page. Continue anyway?
          </p>
          <div className="mt-2 flex flex-wrap gap-2">
            <Button type="button" disabled={busy} onClick={() => void settle('done', true)}>
              Continue
            </Button>
            <Button
              type="button"
              variant="secondary"
              disabled={busy}
              onClick={() => setConfirmLogin(false)}
            >
              Back
            </Button>
          </div>
        </div>
      ) : null}
      {!confirmLogin ? (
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
      ) : null}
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

export function signInBlocksRun(status: string): boolean {
  return status === 'pending' || status === 'ready' || status === 'dispatching';
}

export function useTicketBrowserSignIns(ticketId: string | undefined) {
  return useQuery({
    queryKey: ['browser-sign-ins', ticketId],
    enabled: Boolean(ticketId),
    queryFn: async () => {
      const response = await apiFetch(`/api/tickets/${ticketId}/browser-sign-ins`);
      return z.array(ticketSignInSchema).parse(await response.json());
    },
  });
}

function ticketCardStatus(status: string): 'pending' | 'running' | 'rejected' {
  if (status === 'ready' || status === 'dispatching') return 'running';
  if (status === 'failed' || status === 'cancelled' || status === 'expired') return 'rejected';
  return 'pending';
}

export function TicketBrowserSignIns({ ticketId }: { ticketId: string }) {
  const query = useTicketBrowserSignIns(ticketId);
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
