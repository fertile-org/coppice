import { X } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { Button } from '../../components/ui/button';
import { Input } from '../../components/ui/input';
import type { AgentBrowserBridge } from '../../lib/desktop';

export function tabOrigin(url: string | null | undefined): string {
  if (!url || url === 'about:blank') return '';
  try {
    return new URL(url).origin;
  } catch {
    return url;
  }
}

export function ManageLoginsPanel({
  bridge,
  initialOrigin,
  onClose,
}: {
  bridge: AgentBrowserBridge;
  initialOrigin: string;
  onClose: () => void;
}) {
  const [origin, setOrigin] = useState(initialOrigin);
  const [status, setStatus] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [confirmAll, setConfirmAll] = useState(false);
  const busy = useRef(false);

  useEffect(() => {
    setOrigin(initialOrigin);
  }, [initialOrigin]);

  async function clearSite() {
    if (busy.current) return;
    busy.current = true;
    setError(null);
    setStatus(null);
    try {
      const result = await bridge.clearData({ origin: origin.trim() });
      setStatus(
        result.origin
          ? `Cleared agent browser data for ${result.origin}.`
          : 'Cleared agent browser data.',
      );
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Could not clear site data.');
    } finally {
      busy.current = false;
    }
  }

  async function clearAll() {
    if (busy.current) return;
    busy.current = true;
    setError(null);
    setStatus(null);
    setConfirmAll(false);
    try {
      await bridge.clearData();
      setStatus('Cleared all agent browser data.');
      setOrigin('');
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Could not clear browser data.');
    } finally {
      busy.current = false;
    }
  }

  return (
    <aside
      aria-label="Manage logins"
      className="flex w-full shrink-0 flex-col gap-3 border-t border-border bg-surface-raised p-4 md:w-80 md:border-l md:border-t-0"
      data-testid="agent-browser-clear"
    >
      <div className="flex items-center justify-between gap-2">
        <h2 className="font-display text-base font-semibold text-text-primary">Manage logins</h2>
        <button
          type="button"
          aria-label="Close"
          className="inline-flex h-9 w-9 items-center justify-center rounded-md text-text-secondary hover:bg-paper-200 hover:text-text-primary"
          onClick={onClose}
        >
          <X className="h-4 w-4" aria-hidden />
        </button>
      </div>
      <p className="font-body text-sm text-text-secondary">
        Clear logins and site data from this agent browser. Your Coppice session and your own browser
        stay as they are.
      </p>
      <div className="space-y-1">
        <label htmlFor="agent-browser-origin" className="font-body text-sm text-text-secondary">
          Site URL or origin
        </label>
        <Input
          id="agent-browser-origin"
          value={origin}
          onChange={(event) => setOrigin(event.target.value)}
          placeholder="https://x.com"
          aria-label="Site URL or origin"
        />
      </div>
      <Button
        type="button"
        variant="secondary"
        disabled={!origin.trim()}
        onClick={() => void clearSite()}
      >
        Clear this site
      </Button>
      <hr className="border-border" />
      {confirmAll ? (
        <div className="space-y-3 rounded-md border border-border bg-surface p-3">
          <p className="font-body text-sm font-semibold text-text-primary">
            Clear all agent browser data?
          </p>
          <p className="font-body text-sm text-text-secondary">
            Cookies and site storage for the agent browser will be removed.
          </p>
          <div className="flex flex-wrap gap-2">
            <Button type="button" variant="secondary" onClick={() => setConfirmAll(false)}>
              Cancel
            </Button>
            <Button type="button" variant="destructive" onClick={() => void clearAll()}>
              Clear all
            </Button>
          </div>
        </div>
      ) : (
        <Button type="button" variant="destructive" onClick={() => setConfirmAll(true)}>
          Clear all…
        </Button>
      )}
      {status && (
        <p role="status" className="font-body text-sm text-text-primary">
          {status}
        </p>
      )}
      {error && (
        <p role="alert" className="font-body text-sm text-danger">
          {error}
        </p>
      )}
    </aside>
  );
}
