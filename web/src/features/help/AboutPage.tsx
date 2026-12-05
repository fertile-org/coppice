import { useEffect, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { Button } from '../../components/ui/button';
import { useSession } from '../auth/useSession';
import { SYSTEM_PATHS } from '../system/paths';
import { apiFetch } from '../../lib/api';
import { isDesktopShell, type DesktopAppInfo } from '../../lib/desktop';
import {
  ABOUT_COPY,
  RELEASE_NOTES_URL,
  WEBSITE_URL,
} from './copy';

export type UpdatesCheckState = {
  checkForUpdates?: boolean;
};

type HealthResponse = {
  version?: string;
};

function VersionSkeleton() {
  return (
    <span
      data-testid="about-version-skeleton"
      className="inline-block h-4 w-24 animate-pulse rounded bg-paper-200"
      aria-hidden
    />
  );
}

function formatPlatform(info: DesktopAppInfo): string {
  return `${info.platform} ${info.arch}`;
}

export function AboutPage() {
  const { user } = useSession();
  const navigate = useNavigate();
  const desktop = isDesktopShell();
  const showCheckForUpdates = desktop && user?.role === 'admin';

  const [appInfo, setAppInfo] = useState<DesktopAppInfo | null>(null);
  const [appLoading, setAppLoading] = useState(desktop);
  const [serverVersion, setServerVersion] = useState<string | null>(null);
  const [serverLoading, setServerLoading] = useState(true);
  const [serverError, setServerError] = useState(false);
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    if (!desktop) {
      setAppLoading(false);
      return;
    }
    let cancelled = false;
    window.coppiceDesktop
      ?.appInfo?.()
      .then((info) => {
        if (!cancelled) setAppInfo(info);
      })
      .catch(() => {
        /* App rows stay empty if the bridge fails. */
      })
      .finally(() => {
        if (!cancelled) setAppLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [desktop]);

  useEffect(() => {
    let cancelled = false;
    apiFetch('/api/health')
      .then(async (res) => {
        const body = (await res.json()) as HealthResponse;
        if (cancelled) return;
        if (typeof body.version === 'string' && body.version.trim()) {
          setServerVersion(body.version.trim());
          setServerError(false);
        } else {
          setServerError(true);
        }
      })
      .catch(() => {
        if (!cancelled) setServerError(true);
      })
      .finally(() => {
        if (!cancelled) setServerLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  async function copyDetails() {
    const lines: string[] = [];
    if (desktop && appInfo) {
      lines.push(`${ABOUT_COPY.appVersion}: ${appInfo.version}`);
    }
    if (serverVersion) {
      lines.push(`${ABOUT_COPY.serverVersion}: ${serverVersion}`);
    }
    if (desktop && appInfo) {
      lines.push(`${ABOUT_COPY.platform}: ${formatPlatform(appInfo)}`);
    }
    if (lines.length === 0) return;
    try {
      await navigator.clipboard.writeText(lines.join('\n'));
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      /* Clipboard can be denied; leave the button label alone. */
    }
  }

  function goCheckForUpdates() {
    navigate(SYSTEM_PATHS.updates, {
      state: { checkForUpdates: true } satisfies UpdatesCheckState,
    });
  }

  return (
    <div className="max-w-xl">
      <h1 className="font-display text-2xl font-semibold text-text-primary">
        {ABOUT_COPY.title}
      </h1>
      <p className="mt-2 font-body text-text-secondary">{ABOUT_COPY.intro}</p>

      <section className="mt-6 rounded-md border border-border bg-surface p-4">
        <dl className="space-y-3 font-body text-sm">
          {desktop ? (
            <div className="flex flex-wrap items-baseline justify-between gap-2">
              <dt className="text-text-secondary">{ABOUT_COPY.appVersion}</dt>
              <dd className="text-text-primary">
                {appLoading ? <VersionSkeleton /> : (appInfo?.version ?? '—')}
              </dd>
            </div>
          ) : null}
          <div className="flex flex-wrap items-baseline justify-between gap-2">
            <dt className="text-text-secondary">{ABOUT_COPY.serverVersion}</dt>
            <dd className="text-text-primary">
              {serverLoading ? (
                <VersionSkeleton />
              ) : serverError ? (
                <span className="text-danger" role="alert">
                  {ABOUT_COPY.serverError}
                </span>
              ) : (
                (serverVersion ?? '—')
              )}
            </dd>
          </div>
          {desktop ? (
            <div className="flex flex-wrap items-baseline justify-between gap-2">
              <dt className="text-text-secondary">{ABOUT_COPY.platform}</dt>
              <dd className="text-text-primary">
                {appLoading ? (
                  <VersionSkeleton />
                ) : appInfo ? (
                  formatPlatform(appInfo)
                ) : (
                  '—'
                )}
              </dd>
            </div>
          ) : null}
        </dl>

        <div className="mt-4 flex flex-wrap items-center gap-2">
          {showCheckForUpdates ? (
            <Button type="button" onClick={goCheckForUpdates}>
              {ABOUT_COPY.checkForUpdates}
            </Button>
          ) : null}
          <Button type="button" variant="secondary" onClick={() => void copyDetails()}>
            {copied ? ABOUT_COPY.copied : ABOUT_COPY.copyDetails}
          </Button>
          <Button asChild variant="secondary">
            <a href={WEBSITE_URL} target="_blank" rel="noreferrer">
              {ABOUT_COPY.website}
            </a>
          </Button>
          <Button asChild variant="secondary">
            <a href={RELEASE_NOTES_URL} target="_blank" rel="noreferrer">
              {ABOUT_COPY.releaseNotes}
            </a>
          </Button>
        </div>
      </section>

      <p className="mt-4 font-body text-xs text-text-secondary">{ABOUT_COPY.license}</p>
    </div>
  );
}
