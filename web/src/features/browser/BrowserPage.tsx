import { CircleHelp, Globe, Plus, RotateCw, X } from 'lucide-react';
import {
  useEffect,
  useEffectEvent,
  useRef,
  useState,
  type ReactNode,
} from 'react';
import { useQueryClient } from '@tanstack/react-query';
import { Navigate, useSearchParams } from 'react-router-dom';
import { notifyBrowserHandBack, refreshAfterSignIn, rememberSignInTakeover } from './BrowserSignInCard';
import { ManageLoginsPanel, tabOrigin } from './ManageLoginsPanel';
import { hostsDiffer, signInOpenUrl } from './signInUrl';
import { useToast } from '../../components/ToastProvider';
import { Button } from '../../components/ui/button';
import { Input } from '../../components/ui/input';
import {
  isDesktopShell,
  type AgentBrowserState,
  type AgentBrowserTab,
} from '../../lib/desktop';
import { cn } from '../../lib/utils';

const BROWSER_DOCS_URL = 'https://getcoppice.app/docs/signed-in-sites';

const EMPTY_STATE: AgentBrowserState = {
  activeTabId: null,
  tabs: [],
  holder: null,
  paused: false,
};

function activeTab(state: AgentBrowserState): AgentBrowserTab | null {
  if (!state.activeTabId) return null;
  return state.tabs.find((tab) => tab.id === state.activeTabId) ?? null;
}

export function BrowserPage() {
  const [desktop] = useState(isDesktopShell);
  const bridge = desktop ? window.coppiceDesktop?.agentBrowser : undefined;
  const [state, setState] = useState<AgentBrowserState>(EMPTY_STATE);
  const [address, setAddress] = useState('');
  const [helpOpen, setHelpOpen] = useState(false);
  const [loginsOpen, setLoginsOpen] = useState(false);
  const [params] = useSearchParams();
  const contentRef = useRef<HTMLDivElement>(null);
  const submitting = useRef(false);
  const openedTab = useRef<string | null>(null);
  const requestedTab = params.get('tab');
  const requestedUrl = params.get('url');
  const signInRequest = params.get('signIn');
  const toast = useToast();
  const queryClient = useQueryClient();

  const onState = useEffectEvent((next: AgentBrowserState) => {
    setState(next);
    const tab = activeTab(next);
    if (tab && document.activeElement?.getAttribute('aria-label') !== 'Address') {
      setAddress(tab.url === 'about:blank' ? '' : tab.url);
    }
  });

  useEffect(() => {
    if (!bridge) return;
    let cancelled = false;
    void bridge.getState().then((next) => {
      if (!cancelled) onState(next);
    });
    const stop = bridge.onState(onState);
    void bridge.show();
    return () => {
      cancelled = true;
      stop();
      void bridge.hide();
    };
  }, [bridge]);

  useEffect(() => {
    if (!bridge || (!requestedTab && !requestedUrl)) return;
    const key = `${requestedTab ?? ''}|${requestedUrl ?? ''}`;
    if (openedTab.current === key) return;
    openedTab.current = key;
    void (async () => {
      const before = await bridge.getState();
      let opened = false;
      const targetUrl = requestedUrl ? signInOpenUrl(requestedUrl) : null;
      if (requestedTab) {
        const tab = await bridge.selectTab(requestedTab);
        if (tab) {
          opened = true;
          if (targetUrl && hostsDiffer(tab.url, targetUrl)) {
            await bridge.navigate(requestedTab, targetUrl);
          }
        }
      }
      if (!opened && targetUrl) {
        await bridge.createTab(targetUrl);
        opened = true;
      }
      if (!opened) return;
      await bridge.takeOver();
      // A take-over that was already in progress belongs to someone else.
      if (signInRequest && !before.paused) rememberSignInTakeover(signInRequest);
    })();
  }, [bridge, requestedTab, requestedUrl, signInRequest]);

  useEffect(() => {
    if (!bridge || !contentRef.current) return;
    const el = contentRef.current;

    const pushBounds = () => {
      const rect = el.getBoundingClientRect();
      void bridge.setBounds({
        x: rect.left,
        y: rect.top,
        width: rect.width,
        height: rect.height,
      });
    };

    pushBounds();
    const observer = new ResizeObserver(pushBounds);
    observer.observe(el);
    window.addEventListener('resize', pushBounds);
    return () => {
      observer.disconnect();
      window.removeEventListener('resize', pushBounds);
    };
  }, [bridge, state.tabs.length, state.activeTabId, state.holder, state.paused, loginsOpen]);

  if (!desktop || !bridge) {
    return <Navigate to="/boards" replace />;
  }

  const tab = activeTab(state);
  const empty = state.tabs.length === 0;
  const showError = Boolean(tab?.error);
  const chromeDisabled = empty;

  async function openUrl(raw: string) {
    if (submitting.current) return;
    submitting.current = true;
    try {
      const value = raw.trim();
      if (!value) return;
      if (tab) {
        await bridge!.navigate(tab.id, value);
      } else {
        await bridge!.createTab(value);
      }
    } finally {
      submitting.current = false;
    }
  }

  return (
    <div className="flex h-full min-h-0 flex-col overflow-hidden" data-testid="browser-page">
      {state.tabs.length > 0 && (
        <div
          className="flex gap-0.5 overflow-x-auto bg-paper-100 px-1.5 pt-1.5"
          role="tablist"
          aria-label="Browser tabs"
        >
          {state.tabs.map((item) => {
            const selected = item.id === state.activeTabId;
            return (
              <div
                key={item.id}
                role="tab"
                aria-selected={selected}
                className={cn(
                  'flex min-h-11 items-center gap-2 whitespace-nowrap rounded-t-lg px-3 py-2 font-body text-sm',
                  selected
                    ? 'bg-surface-raised text-text-primary'
                    : 'text-text-secondary hover:text-text-primary',
                )}
              >
                <button
                  type="button"
                  className="max-w-[12rem] truncate text-left"
                  onClick={() => void bridge.selectTab(item.id)}
                >
                  {item.title}
                </button>
                <button
                  type="button"
                  className="inline-flex h-7 w-7 items-center justify-center rounded-md text-text-secondary hover:bg-paper-200 hover:text-text-primary"
                  aria-label={`Close ${item.title}`}
                  onClick={() => void bridge.closeTab(item.id)}
                >
                  <X className="h-3.5 w-3.5" aria-hidden />
                </button>
              </div>
            );
          })}
          <button
            type="button"
            className="inline-flex min-h-11 items-center px-3.5 font-body text-lg text-text-secondary hover:text-text-primary"
            aria-label="New tab"
            onClick={() => void bridge.createTab('about:blank')}
          >
            <Plus className="h-4 w-4" aria-hidden />
          </button>
        </div>
      )}

      <div className="relative flex items-center gap-1.5 border-b border-border p-2">
        <ChromeButton
          label="Back"
          disabled={chromeDisabled || !tab?.canGoBack}
          onClick={() => tab && void bridge.goBack(tab.id)}
        >
          ←
        </ChromeButton>
        <ChromeButton
          label="Forward"
          disabled={chromeDisabled || !tab?.canGoForward}
          onClick={() => tab && void bridge.goForward(tab.id)}
        >
          →
        </ChromeButton>
        <ChromeButton
          label="Reload"
          disabled={chromeDisabled}
          onClick={() => tab && void bridge.reload(tab.id)}
        >
          <RotateCw className="h-4 w-4" aria-hidden />
        </ChromeButton>
        <form
          className="min-w-0 flex-1"
          onSubmit={(event) => {
            event.preventDefault();
            void openUrl(address);
          }}
        >
          <Input
            value={address}
            onChange={(event) => setAddress(event.target.value)}
            placeholder="Enter an address"
            aria-label="Address"
            className="h-11"
          />
        </form>
        <button
          type="button"
          aria-expanded={loginsOpen}
          aria-controls="browser-manage-logins"
          className={cn(
            'inline-flex h-11 shrink-0 items-center rounded-lg border px-3 font-body text-sm',
            loginsOpen
              ? 'border-accent bg-accent-muted text-accent'
              : 'border-border bg-surface-raised text-text-primary hover:bg-paper-200',
          )}
          onClick={() => {
            setHelpOpen(false);
            setLoginsOpen((open) => !open);
          }}
        >
          Manage logins
        </button>
        <button
          type="button"
          aria-label="About this browser"
          aria-expanded={helpOpen}
          aria-controls="browser-help"
          className="inline-flex h-11 w-11 shrink-0 items-center justify-center rounded-lg border border-border bg-surface-raised font-body text-base text-text-primary hover:bg-paper-200"
          onClick={() => {
            setLoginsOpen(false);
            setHelpOpen((open) => !open);
          }}
        >
          <CircleHelp className="h-4 w-4" aria-hidden />
        </button>
        {helpOpen && (
          <div
            id="browser-help"
            role="dialog"
            aria-label="About this browser"
            className="absolute right-2 top-full z-20 mt-1 w-[min(22rem,calc(100%-1rem))] rounded-lg border border-border bg-surface-raised p-3 shadow-md"
          >
            <p className="font-body text-sm font-semibold text-text-primary">About this browser</p>
            <ul className="mt-2 list-disc space-y-1.5 pl-4 font-body text-sm text-text-secondary">
              <li>This is a separate browser that agents can use.</li>
              <li>Sign in to a site here once. Agents can then read it, or act on it, for you.</li>
              <li>Logins stay after a restart, and they stay apart from your own browser.</li>
              <li>Open it when an agent needs a login, or when you want to see a site the way the agent sees it.</li>
            </ul>
            <a
              href={BROWSER_DOCS_URL}
              target="_blank"
              rel="noreferrer"
              className="mt-2 inline-block font-body text-sm text-accent hover:underline"
            >
              Read more
            </a>
          </div>
        )}
      </div>

      {state.holder && (
        <div
          className={cn(
            'flex flex-wrap items-center gap-3 border-b px-3 py-2.5',
            state.paused
              ? 'border-column-in-qa-border bg-column-in-qa-bg text-column-in-qa-accent'
              : 'border-column-ready-border bg-column-ready-bg text-column-ready-accent',
          )}
          data-testid="agent-browser-banner"
          role="status"
        >
          <span
            className={cn(
              'inline-block h-2.5 w-2.5 shrink-0 rounded-full',
              state.paused
                ? 'bg-warning'
                : 'animate-pulse bg-moss-600',
            )}
            aria-hidden
          />
          <p className="min-w-[12.5rem] flex-1 font-body text-sm text-text-primary">
            {state.paused ? (
              <>
                <span className="font-semibold">{state.holder.agentName}</span> is paused while
                you use the browser. Its next browser step waits for you.
              </>
            ) : (
              <>
                <span className="font-semibold">{state.holder.agentName}</span> is using this
                browser · {state.holder.contextLabel} · {state.holder.mode}
              </>
            )}
          </p>
          <Button
            type="button"
            className="min-h-11"
            onClick={() => {
              if (!state.paused) {
                void bridge.takeOver();
                return;
              }
              const url = activeTab(state)?.url;
              void bridge.handBack().then(async () => {
                await refreshAfterSignIn(queryClient);
                const result = await notifyBrowserHandBack(url).catch(() => ({
                  matched: -1,
                  pending: 0,
                }));
                if (result.matched === 0 && result.pending > 0) {
                  toast.info(
                    'No sign-in was waiting for this site. If you signed in, use Done on the sign-in card.',
                  );
                }
              });
            }}
          >
            {state.paused ? 'Hand back' : 'Take over'}
          </Button>
        </div>
      )}

      <div className="flex min-h-0 flex-1 flex-col md:flex-row">
        <div
          ref={contentRef}
          className="relative min-h-0 min-w-0 flex-1 bg-surface-raised"
          data-testid="browser-content"
        >
          {empty && (
            <div
              className="absolute inset-0 flex flex-col items-center justify-center gap-2 px-6 text-center"
              data-testid="browser-empty"
            >
              <Globe className="h-8 w-8 text-text-muted" aria-hidden />
              <p className="font-body text-sm font-semibold text-text-primary">
                Sign in once, and agents can read these sites.
              </p>
              <p className="max-w-md font-body text-sm text-text-secondary">
                Type an address above and sign in. Logins stay here after a restart and are kept
                apart from your own browser.
              </p>
            </div>
          )}
          {showError && tab && (
            <div
              className="absolute inset-0 flex flex-col items-center justify-center gap-2.5 px-6 text-center"
              data-testid="browser-error"
            >
              <p className="font-body text-sm font-semibold text-danger">
                This page didn&apos;t load.
              </p>
              <p className="max-w-md font-body text-sm text-text-secondary">
                The site couldn&apos;t be reached ({tab.error}). Check your connection, then reload.
              </p>
              <Button
                type="button"
                variant="secondary"
                data-testid="browser-error-reload"
                onClick={() => void bridge.reload(tab.id)}
              >
                Reload
              </Button>
              <p className="mt-4 font-body text-xs text-text-muted">
                Clear logins with Manage logins.
              </p>
            </div>
          )}
        </div>
        {loginsOpen && (
          <div id="browser-manage-logins" className="flex min-h-0 shrink-0 md:h-full">
            <ManageLoginsPanel
              bridge={bridge}
              initialOrigin={tabOrigin(tab?.url)}
              onClose={() => setLoginsOpen(false)}
            />
          </div>
        )}
      </div>
    </div>
  );
}

function ChromeButton({
  label,
  disabled,
  onClick,
  children,
}: {
  label: string;
  disabled?: boolean;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      aria-label={label}
      disabled={disabled}
      onClick={onClick}
      className={cn(
        'inline-flex h-11 w-11 shrink-0 items-center justify-center rounded-lg border border-border bg-surface-raised font-body text-base text-text-primary',
        'hover:bg-paper-200 disabled:cursor-not-allowed disabled:opacity-40',
      )}
    >
      {children}
    </button>
  );
}
