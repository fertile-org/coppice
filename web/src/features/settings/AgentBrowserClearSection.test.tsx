import '@testing-library/jest-dom/vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ConfirmProvider } from '../../components/ui/confirm-dialog';
import type { AgentBrowserBridge } from '../../lib/desktop';
import { AgentBrowserClearSection } from './AgentBrowserClearSection';

function renderSection() {
  return render(
    <ConfirmProvider>
      <AgentBrowserClearSection />
    </ConfirmProvider>,
  );
}

describe('AgentBrowserClearSection', () => {
  afterEach(() => {
    delete window.coppiceDesktop;
  });

  it('is absent without the desktop bridge', () => {
    const { container } = renderSection();
    expect(container).toBeEmptyDOMElement();
  });

  it('clears one site and all sites through the bridge', async () => {
    const clearData = vi.fn(async (options?: { origin?: string }) => ({
      cleared: true,
      origin: options?.origin ? 'https://x.com' : null,
    }));
    window.coppiceDesktop = {
      pickDirectory: async () => null,
      agentBrowser: {
        clearData,
      } as unknown as AgentBrowserBridge,
    };

    renderSection();
    expect(screen.getByRole('region', { name: 'Browser' })).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText('Site URL or origin'), {
      target: { value: 'https://x.com' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Clear site' }));
    await waitFor(() =>
      expect(clearData).toHaveBeenCalledWith({ origin: 'https://x.com' }),
    );
    expect(
      await screen.findByText('Cleared agent browser data for https://x.com.'),
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Clear all' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Clear all' }));
    await waitFor(() => expect(clearData).toHaveBeenCalledWith());
    expect(await screen.findByText('Cleared all agent browser data.')).toBeInTheDocument();
  });
});
