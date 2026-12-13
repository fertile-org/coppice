import { apiFetch } from '../../lib/api';

/**
 * Same request as the Approve plan button. `skipHumanReview` and `autoMerge`
 * are sent only when given; leaving them out keeps the ticket's current flags.
 * `acceptRecommended` lets Approve proceed when live sets still use the
 * agent's recommendation (no explicit pick).
 */
export async function approveTicketPlan(
  ticketId: string,
  skipHumanReview?: boolean,
  acceptRecommended?: boolean,
  autoMerge?: boolean,
): Promise<unknown> {
  const body: {
    skipHumanReview?: boolean;
    autoMerge?: boolean;
    acceptRecommended?: boolean;
  } = {};
  if (skipHumanReview !== undefined) body.skipHumanReview = skipHumanReview;
  if (autoMerge !== undefined) body.autoMerge = autoMerge;
  if (acceptRecommended) body.acceptRecommended = true;
  const res = await apiFetch(`/api/tickets/${ticketId}/approve-plan`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: Object.keys(body).length === 0 ? undefined : JSON.stringify(body),
  });
  return res.json();
}
