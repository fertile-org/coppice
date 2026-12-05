import { useRef, useState } from 'react';
import { Button } from '../../components/ui/button';
import { Input } from '../../components/ui/input';
import { useConfirm } from '../../components/ui/confirm-dialog';
import { isDesktopShell, type AgentBrowserBridge } from '../../lib/desktop';

export function AgentBrowserClearSection() {
  const [desktop] = useState(isDesktopShell);
  const bridge = desktop ? window.coppiceDesktop?.agentBrowser : undefined;
  if (!desktop || !bridge) return null;
  return <AgentBrowserClearSectionInner bridge={bridge} />;
}

function AgentBrowserClearSectionInner({ bridge }: { bridge: AgentBrowserBridge }) {
  const confirm = useConfirm();
  const [origin, setOrigin] = useState('');
  const [status, setStatus] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const busy = useRef(false);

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
    const ok = await confirm({
      title: 'Clear all agent browser data?',
      description: 'Cookies and site storage for the agent browser will be removed.',
      danger: true,
      confirmLabel: 'Clear all',
    });
    if (!ok) return;
    busy.current = true;
    setError(null);
    setStatus(null);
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
    <section aria-label="Browser" className="space-y-3" data-testid="agent-browser-clear">
      <h2 className="border-b border-border pb-2 font-display text-lg font-semibold text-text-primary">
        Browser
      </h2>
      <p className="font-body text-sm text-text-secondary">
        Clear logins and site data from the agent browser profile. This does not touch the Coppice
        app session or your system browser.
      </p>
      <div className="flex flex-wrap items-end gap-2">
        <div className="min-w-[16rem] flex-1 space-y-1">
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
          Clear site
        </Button>
        <Button type="button" variant="destructive" onClick={() => void clearAll()}>
          Clear all
        </Button>
      </div>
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
    </section>
  );
}
