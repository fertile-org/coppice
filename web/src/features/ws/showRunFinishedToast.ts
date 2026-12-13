import type { ToastOptions } from '../../components/ToastProvider';
import {
  runFinishedToastCopy,
  runFinishedToastOptions,
} from './runFinishedToastCopy';
import type { AgentRunFinishedPayload } from './useEventSocket';

interface ToastApi {
  success: (message: string, opts?: ToastOptions) => void;
  error: (message: string, opts?: ToastOptions) => void;
  warning: (message: string, opts?: ToastOptions) => void;
}

/** Push a run-finished toast; every variant opens the ticket on click. */
export function showRunFinishedToast(
  toast: ToastApi,
  payload: AgentRunFinishedPayload,
  openTicket: (ticketId: string) => void,
): void {
  const copy = runFinishedToastCopy(payload);
  const opts = runFinishedToastOptions(copy, () => {
    openTicket(payload.ticket_id);
  });
  if (copy.variant === 'success') {
    toast.success(copy.message, opts);
    return;
  }
  if (copy.variant === 'warning') {
    toast.warning(copy.message, opts);
    return;
  }
  toast.error(copy.message, opts);
}
