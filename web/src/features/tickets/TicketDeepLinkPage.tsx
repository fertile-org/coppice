import { Navigate, useParams } from 'react-router-dom';
import { ApiError } from '../../lib/api';
import { useTicket } from './useTicket';

/** `/tickets/:ticketId` → board drawer, or a not-found message. */
export function TicketDeepLinkPage() {
  const { ticketId } = useParams<{ ticketId: string }>();
  const { data, isPending, isError, error } = useTicket(ticketId, {
    retry: false,
  });

  if (!ticketId) {
    return (
      <p className="p-6 font-body text-sm text-text-primary" role="alert">
        Ticket not found
      </p>
    );
  }

  if (isPending) {
    return (
      <p className="p-6 font-body text-sm text-text-muted">Loading ticket…</p>
    );
  }

  if (isError) {
    const notFound = error instanceof ApiError && error.status === 404;
    return (
      <p className="p-6 font-body text-sm text-text-primary" role="alert">
        {notFound ? 'Ticket not found' : 'Unable to open ticket'}
      </p>
    );
  }

  if (!data) {
    return (
      <p className="p-6 font-body text-sm text-text-primary" role="alert">
        Ticket not found
      </p>
    );
  }

  return (
    <Navigate
      to={`/boards/${data.boardId}?ticket=${data.id}`}
      replace
    />
  );
}
