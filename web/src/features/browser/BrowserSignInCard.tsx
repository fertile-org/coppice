import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { z } from 'zod';
import { Button } from '../../components/ui/button';
import { apiFetch } from '../../lib/api';
import { isDesktopShell } from '../../lib/desktop';
import { chatMessagesQueryKey } from '../chat/useChat';

export async function notifyBrowserHandBack(url: string | null | undefined) {
  if (!url || url === 'about:blank') return;
  await apiFetch('/api/browser-sign-ins/hand-back', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ url }),
  });
}

export function BrowserSignInCard({
  id,
  summary,
  reason,
  tabId,
  status,
  sessionId,
  ticketId,
}: {
  id: string;
  summary: string;
  reason?: string;
  tabId?: string | null;
  status: 'pending' | 'executed' | 'rejected';
  sessionId?: string;
  ticketId?: string;
}) {
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  if (status === 'executed') {
    return (
      <p className="mt-2 font-body text-sm text-text-secondary" data-testid="browser-sign-in-done">
        Signed in. Continuing.
      </p>
    );
  }
  if (status === 'rejected') {
    return (
      <p className="mt-2 font-body text-sm text-text-secondary" data-testid="browser-sign-in-closed">
        {summary || 'Cancelled.'}
      </p>
    );
  }

  async function settle(path: 'done' | 'cancel') {
    setBusy(true);
    setError(null);
    try {
      if (path === 'done' && isDesktopShell() && window.coppiceDesktop?.agentBrowser) {
        await window.coppiceDesktop.agentBrowser.handBack();
      }
      await apiFetch(`/api/browser-sign-ins/${id}/${path}`, { method: 'POST' });
      if (sessionId) {
        await queryClient.invalidateQueries({ queryKey: chatMessagesQueryKey(sessionId) });
      }
      if (ticketId) {
        await queryClient.invalidateQueries({ queryKey: ['browser-sign-ins', ticketId] });
      }
      await queryClient.invalidateQueries({ queryKey: ['tickets'] });
    } catch {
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
          disabled={busy || !tabId}
          onClick={() => {
            if (!tabId) return;
            navigate(`/browser?tab=${encodeURIComponent(tabId)}`);
          }}
        >
          Open Browser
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
});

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
          summary={card.summary}
          reason={card.reason}
          tabId={card.tabId}
          status="pending"
          ticketId={ticketId}
        />
      ))}
    </div>
  );
}
