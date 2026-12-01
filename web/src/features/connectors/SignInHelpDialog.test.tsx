import '@testing-library/jest-dom/vitest';
import { describe, expect, it, vi, beforeEach } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { SignInHelpDialog } from './SignInHelpDialog';

const recheckConnector = vi.fn();

vi.mock('../tools/useConnectorDiagnostics', () => ({
  recheckConnector: (...args: unknown[]) => recheckConnector(...args),
  TOOL_CONNECTORS_QUERY_KEY: ['tool-connectors'],
}));

describe('SignInHelpDialog', () => {
  beforeEach(() => {
    recheckConnector.mockReset();
  });

  it('calls onSignedIn when Check again finds the connector ready', async () => {
    recheckConnector.mockResolvedValue({
      id: 'cursor',
      displayName: 'Cursor',
      enabled: true,
      readiness: 'ready',
    });
    const onSignedIn = vi.fn();
    const client = new QueryClient();

    render(
      <QueryClientProvider client={client}>
        <SignInHelpDialog
          open
          onOpenChange={vi.fn()}
          connectorId="cursor"
          displayName="Cursor"
          command="cursor-agent login"
          onSignedIn={onSignedIn}
        />
      </QueryClientProvider>,
    );

    expect(screen.getByText('cursor-agent login')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Check again' }));
    await waitFor(() => expect(onSignedIn).toHaveBeenCalledTimes(1));
    expect(
      screen.getByText(/Cursor is signed in\. You can run the agent now\./),
    ).toBeInTheDocument();
  });
});
