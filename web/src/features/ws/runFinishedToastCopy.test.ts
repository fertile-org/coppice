import { describe, expect, it } from 'vitest';
import {
  runFinishedToastCopy,
  runFinishedToastOptions,
} from './runFinishedToastCopy';
import type { AgentRunFinishedPayload } from './useEventSocket';

function payload(
  overrides: Partial<AgentRunFinishedPayload> = {},
): AgentRunFinishedPayload {
  return {
    type: 'agent_run.finished',
    run_id: 'run1',
    ticket_id: 'sxijx0rb6ziy',
    agent_id: 'agent1',
    status: 'succeeded',
    ...overrides,
  };
}

describe('runFinishedToastCopy', () => {
  it('builds succeeded toast with agent, outcome, status pill, and title', () => {
    const copy = runFinishedToastCopy(
      payload({
        agent_name: 'Frontend Engineer',
        ticket_title: 'Improve the notification content',
        ticket_status: 'in_review',
        outcome: 'succeeded',
      }),
    );

    expect(copy).toEqual({
      message: 'Frontend Engineer run succeeded',
      detail: 'Improve the notification content',
      detailTitle: 'Improve the notification content',
      statusPill: 'In Review',
      variant: 'success',
      persistent: false,
    });
  });

  it('uses warning for blocked and error for failed/cancelled', () => {
    expect(
      runFinishedToastCopy(
        payload({
          status: 'blocked',
          outcome: 'blocked',
          ticket_status: 'in_qa',
          agent_name: 'QC',
          ticket_title: 'CI build',
        }),
      ).variant,
    ).toBe('warning');

    expect(
      runFinishedToastCopy(
        payload({
          status: 'blocked',
          outcome: 'failed',
          agent_name: 'Frontend Engineer',
          ticket_title: 'Improve the notification content',
          ticket_status: 'in_progress',
        }),
      ),
    ).toMatchObject({
      message: 'Frontend Engineer run failed',
      variant: 'error',
      persistent: true,
    });

    expect(
      runFinishedToastCopy(payload({ status: 'cancelled', outcome: 'cancelled' }))
        .variant,
    ).toBe('error');
  });

  it('falls back when enrichment fields are missing', () => {
    const copy = runFinishedToastCopy(payload({ status: 'succeeded' }));
    expect(copy.message).toBe('Agent run succeeded');
    expect(copy.detail).toBe('Ticket sxijx0rb');
    expect(copy.detailTitle).toBeUndefined();
    expect(copy.statusPill).toBeUndefined();
    expect(copy.variant).toBe('success');
  });

  it('prefers outcome over status for wording', () => {
    const copy = runFinishedToastCopy(
      payload({ status: 'blocked', outcome: 'failed' }),
    );
    expect(copy.message).toBe('Agent run failed');
    expect(copy.variant).toBe('error');
  });

  it('maps options for ToastProvider', () => {
    const onClick = () => undefined;
    const copy = runFinishedToastCopy(
      payload({
        agent_name: 'PM',
        ticket_title: 'Long title',
        ticket_status: 'plan_review',
        outcome: 'succeeded',
      }),
    );
    expect(runFinishedToastOptions(copy, onClick)).toEqual({
      detail: 'Long title',
      detailTitle: 'Long title',
      statusPill: 'Plan Review',
      persistent: false,
      onClick,
    });
  });
});
