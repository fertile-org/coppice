import '@testing-library/jest-dom/vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MemoryRouter, Route, Routes, useLocation } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { SessionContext, type SessionContextValue } from '../auth/useSession';
import { SYSTEM_PATHS } from '../system/paths';
import { AboutPage } from './AboutPage';
import { ABOUT_COPY, RELEASE_NOTES_URL, WEBSITE_URL } from './copy';

const memberSession: SessionContextValue = {
  user: { id: 'user-1', email: 'ada@example.com', role: 'member' },
  loading: false,
  desktopMode: false,
  establishSession: () => undefined,
  logout: async () => undefined,
};

const adminSession: SessionContextValue = {
  ...memberSession,
  user: { id: 'admin-1', email: 'admin@example.com', role: 'admin' },
};

function LocationProbe() {
  const location = useLocation();
  return (
    <div data-testid="location">
      {location.pathname}:{JSON.stringify(location.state)}
    </div>
  );
}

function renderAbout(
  session: SessionContextValue,
  fetchImpl?: typeof fetch,
) {
  if (fetchImpl) {
    vi.stubGlobal('fetch', fetchImpl);
  } else {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => new Response(JSON.stringify({ version: '0.4.2' }), { status: 200 })),
    );
  }
  return render(
    <MemoryRouter initialEntries={['/help/about']}>
      <SessionContext.Provider value={session}>
        <Routes>
          <Route path="/help/about" element={<AboutPage />} />
          <Route
            path={SYSTEM_PATHS.updates}
            element={
              <>
                <LocationProbe />
                <div>Updates page</div>
              </>
            }
          />
        </Routes>
      </SessionContext.Provider>
    </MemoryRouter>,
  );
}

describe('AboutPage', () => {
  beforeEach(() => {
    delete window.coppiceDesktop;
  });

  afterEach(() => {
    delete window.coppiceDesktop;
    vi.unstubAllGlobals();
  });

  it('shows only the server version in a browser', async () => {
    renderAbout(memberSession);
    expect(screen.getByRole('heading', { name: ABOUT_COPY.title })).toBeInTheDocument();
    expect(await screen.findByText('0.4.2')).toBeInTheDocument();
    expect(screen.queryByText(ABOUT_COPY.appVersion)).not.toBeInTheDocument();
    expect(screen.queryByText(ABOUT_COPY.platform)).not.toBeInTheDocument();
    expect(screen.getByText(ABOUT_COPY.serverVersion)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: ABOUT_COPY.checkForUpdates })).not.toBeInTheDocument();
    expect(screen.getByRole('link', { name: ABOUT_COPY.website })).toHaveAttribute(
      'href',
      WEBSITE_URL,
    );
    expect(screen.getByRole('link', { name: ABOUT_COPY.releaseNotes })).toHaveAttribute(
      'href',
      RELEASE_NOTES_URL,
    );
  });

  it('shows app and platform rows on desktop and Check for updates for admins', async () => {
    window.coppiceDesktop = {
      pickDirectory: vi.fn(async () => null),
      appInfo: vi.fn(async () => ({
        version: '0.4.2',
        platform: 'linux',
        arch: 'x64',
        macInPlaceUpdates: false,
      })),
    };
    renderAbout(adminSession);
    expect(await screen.findByText(ABOUT_COPY.appVersion)).toBeInTheDocument();
    expect(screen.getByText(ABOUT_COPY.platform)).toBeInTheDocument();
    expect(await screen.findByText('linux x64')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: ABOUT_COPY.checkForUpdates })).toBeInTheDocument();
  });

  it('hides Check for updates for desktop non-admins', async () => {
    window.coppiceDesktop = {
      pickDirectory: vi.fn(async () => null),
      appInfo: vi.fn(async () => ({
        version: '0.4.2',
        platform: 'linux',
        arch: 'x64',
        macInPlaceUpdates: false,
      })),
    };
    renderAbout(memberSession);
    expect(await screen.findByText(ABOUT_COPY.appVersion)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: ABOUT_COPY.checkForUpdates })).not.toBeInTheDocument();
  });

  it('shows an inline error when the server version fails', async () => {
    renderAbout(
      memberSession,
      vi.fn(async () => new Response('nope', { status: 500 })),
    );
    expect(await screen.findByRole('alert')).toHaveTextContent(ABOUT_COPY.serverError);
  });

  it('navigates to Updates with one-shot check state', async () => {
    window.coppiceDesktop = {
      pickDirectory: vi.fn(async () => null),
      appInfo: vi.fn(async () => ({
        version: '0.4.2',
        platform: 'darwin',
        arch: 'arm64',
        macInPlaceUpdates: true,
      })),
    };
    renderAbout(adminSession);
    fireEvent.click(await screen.findByRole('button', { name: ABOUT_COPY.checkForUpdates }));
    await waitFor(() => {
      expect(screen.getByTestId('location').textContent).toBe(
        `${SYSTEM_PATHS.updates}:${JSON.stringify({ checkForUpdates: true })}`,
      );
    });
  });

  it('copies version details', async () => {
    const writeText = vi.fn(async () => undefined);
    Object.assign(navigator, { clipboard: { writeText } });
    window.coppiceDesktop = {
      pickDirectory: vi.fn(async () => null),
      appInfo: vi.fn(async () => ({
        version: '0.4.2',
        platform: 'linux',
        arch: 'x64',
        macInPlaceUpdates: false,
      })),
    };
    renderAbout(adminSession);
    await screen.findByText('linux x64');
    fireEvent.click(screen.getByRole('button', { name: ABOUT_COPY.copyDetails }));
    await waitFor(() => {
      expect(writeText).toHaveBeenCalledWith(
        'App version: 0.4.2\nServer version: 0.4.2\nPlatform: linux x64',
      );
    });
  });
});
