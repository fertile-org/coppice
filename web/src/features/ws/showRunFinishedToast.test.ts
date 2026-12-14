import { describe, expect, it, vi } from 'vitest';
import { showRunFinishedToast } from './showRunFinishedToast';
import type { AgentRunFinishedPayload } from './useEventSocket';

function payload(
  overrides: Partial<AgentRunFinishedPayload> = {},
): AgentRunFinishedPayload {
  return {
    type: 'agent_run.finished',
    run_id: 'run1',
    ticket_id: 'ticket-abc',
    agent_id: 'agent1',
    status: 'succeeded',
    ...overrides,
  };
}

describe('showRunFinishedToast', () => {
  it('opens the ticket from success, blocked, and failed toasts', () => {
    const openTicket = vi.fn();
    const toast = {
      success: vi.fn(),
      warning: vi.fn(),
      error: vi.fn(),
    };

    showRunFinishedToast(
      toast,
      payload({
        status: 'succeeded',
        outcome: 'succeeded',
        ticket_title: 'A',
      }),
      openTicket,
    );
    expect(toast.success).toHaveBeenCalledOnce();
    const successOpts = toast.success.mock.calls[0][1];
    successOpts.onClick();
    expect(openTicket).toHaveBeenCalledWith('ticket-abc');

    showRunFinishedToast(
      toast,
      payload({ status: 'blocked', outcome: 'blocked', ticket_id: 't-blocked' }),
      openTicket,
    );
    expect(toast.warning).toHaveBeenCalledOnce();
    toast.warning.mock.calls[0][1].onClick();
    expect(openTicket).toHaveBeenCalledWith('t-blocked');

    showRunFinishedToast(
      toast,
      payload({ status: 'failed', outcome: 'failed', ticket_id: 't-failed' }),
      openTicket,
    );
    expect(toast.error).toHaveBeenCalledOnce();
    toast.error.mock.calls[0][1].onClick();
    expect(openTicket).toHaveBeenCalledWith('t-failed');
  });
});
