import '@testing-library/jest-dom/vitest';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MemoryRouter, Route, Routes, useSearchParams } from 'react-router-dom';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { BrowserSignInCard } from './BrowserSignInCard';

function BrowserTarget() {
  const [params] = useSearchParams();
  return <div>Opened {params.get('tab')}</div>;
}

function renderCard() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <Routes>
          <Route
            path="/"
            element={
              <BrowserSignInCard
                id="req-1"
                summary="Waiting for you to sign in to substack.com"
                reason="The draft is behind a login."
                tabId="tab-1"
                status="pending"
              />
            }
          />
          <Route path="/browser" element={<BrowserTarget />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

describe('BrowserSignInCard', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('opens the browser on the waiting tab', () => {
    renderCard();
    fireEvent.click(screen.getByRole('button', { name: 'Open Browser' }));
    expect(screen.getByText('Opened tab-1')).toBeInTheDocument();
  });

  it('marks the sign-in done', async () => {
    const fetchMock = vi.fn(async () => new Response(null, { status: 204 }));
    vi.stubGlobal('fetch', fetchMock);
    renderCard();
    fireEvent.click(screen.getByRole('button', { name: 'Done' }));
    await waitFor(() => {
      expect(fetchMock).toHaveBeenCalledWith(
        '/api/browser-sign-ins/req-1/done',
        expect.objectContaining({ method: 'POST' }),
      );
    });
  });
});
