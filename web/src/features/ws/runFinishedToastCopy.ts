import type { TicketStatus } from '../board/columns';
import { statusLabel } from '../tickets/useTicket';
import type { AgentRunFinishedPayload } from './useEventSocket';
import type { ToastOptions } from '../../components/ToastProvider';

export type RunFinishedToastVariant = 'success' | 'warning' | 'error';

export interface RunFinishedToastCopy {
  message: string;
  detail: string;
  detailTitle?: string;
  statusPill?: string;
  variant: RunFinishedToastVariant;
  persistent: boolean;
}

const TICKET_STATUSES = new Set<string>([
  'backlog',
  'ready',
  'plan_review',
  'in_progress',
  'in_review',
  'in_qa',
  'wait_for_final_review',
  'done',
]);

function shortTicketId(ticketId: string): string {
  return ticketId.slice(0, 8);
}

function pillForStatus(status: string | null | undefined): string | undefined {
  if (!status || !TICKET_STATUSES.has(status)) return undefined;
  return statusLabel(status as TicketStatus);
}

/**
 * Build toast copy for an `agent_run.finished` payload.
 * Missing enrichment fields fall back to "Agent run {outcome|status}" and a short ticket id.
 */
export function runFinishedToastCopy(
  payload: AgentRunFinishedPayload,
): RunFinishedToastCopy {
  const outcome = (payload.outcome ?? payload.status).trim() || payload.status;
  const agentName = payload.agent_name?.trim() || 'Agent';
  const message = `${agentName} run ${outcome}`;

  const title = payload.ticket_title?.trim();
  const detail = title || `Ticket ${shortTicketId(payload.ticket_id)}`;

  const variant: RunFinishedToastVariant =
    outcome === 'succeeded'
      ? 'success'
      : outcome === 'blocked'
        ? 'warning'
        : 'error';

  return {
    message,
    detail,
    detailTitle: title || undefined,
    statusPill: pillForStatus(payload.ticket_status),
    variant,
    persistent: variant === 'error',
  };
}

/** Map copy into ToastProvider options (caller supplies onClick). */
export function runFinishedToastOptions(
  copy: RunFinishedToastCopy,
  onClick: () => void,
): ToastOptions {
  return {
    detail: copy.detail,
    detailTitle: copy.detailTitle,
    statusPill: copy.statusPill,
    persistent: copy.persistent,
    onClick,
  };
}
