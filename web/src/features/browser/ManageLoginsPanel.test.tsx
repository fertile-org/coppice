import '@testing-library/jest-dom/vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import type { AgentBrowserBridge } from '../../lib/desktop';
import { ManageLoginsPanel, tabOrigin } from './ManageLoginsPanel';

describe('tabOrigin', () => {
  it('returns the origin or blank for empty tabs', () => {
    expect(tabOrigin('https://x.com/home')).toBe('https://x.com');
    expect(tabOrigin('about:blank')).toBe('');
    expect(tabOrigin(null)).toBe('');
  });
});

describe('ManageLoginsPanel', () => {
  it('clears one site and all sites through the bridge', async () => {
    const clearData = vi.fn(async (options?: { origin?: string }) => ({
      cleared: true,
      origin: options?.origin ? 'https://x.com' : null,
    }));
    const bridge = { clearData } as unknown as AgentBrowserBridge;

    render(
      <ManageLoginsPanel
        bridge={bridge}
        initialOrigin="https://x.com"
        onClose={() => undefined}
      />,
    );
    expect(screen.getByRole('complementary', { name: 'Manage logins' })).toBeInTheDocument();
    expect(screen.getByLabelText('Site URL or origin')).toHaveValue('https://x.com');

    fireEvent.click(screen.getByRole('button', { name: 'Clear this site' }));
    await waitFor(() =>
      expect(clearData).toHaveBeenCalledWith({ origin: 'https://x.com' }),
    );
    expect(
      await screen.findByText('Cleared agent browser data for https://x.com.'),
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Clear all…' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Clear all' }));
    await waitFor(() => expect(clearData).toHaveBeenCalledWith());
    expect(await screen.findByText('Cleared all agent browser data.')).toBeInTheDocument();
  });
});
