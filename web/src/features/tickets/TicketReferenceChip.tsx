import type { MouseEvent, ReactNode } from 'react';
import { isDesktopShell } from '../../lib/desktop';
import { cn } from '../../lib/utils';
import { statusLabel, useTicket } from './useTicket';
import { useOpenTicket } from './useOpenTicket';
import { isModifiedClick } from './inAppNavigate';
import { ticketDeepLinkPath } from './ticketIdReference';

function statusDotClass(
  status: string,
  tone?: 'waiting' | 'blocked' | 'failed',
): string {
  if (tone === 'failed') return 'bg-danger';
  if (tone === 'blocked') return 'bg-warning';
  if (status === 'ready') return 'bg-accent';
  return 'bg-text-muted';
}

function handleChipClick(
  event: MouseEvent<HTMLAnchorElement>,
  open: () => void,
): void {
  if (isDesktopShell()) {
    event.preventDefault();
    open();
    return;
  }
  if (isModifiedClick(event)) return;
  event.preventDefault();
  open();
}

function ResolvedTicketChip({
  ticketId,
  title,
  status,
  tone,
  statusTitle,
}: {
  ticketId: string;
  title: string;
  status: string;
  tone?: 'waiting' | 'blocked' | 'failed';
  statusTitle: string;
}) {
  const openTicket = useOpenTicket();

  return (
    <a
      href={ticketDeepLinkPath(ticketId)}
      title={`Open ticket · ${statusTitle}`}
      data-testid="ticket-reference-chip"
      onClick={(event) =>
        handleChipClick(event, () => {
          void openTicket(ticketId);
        })
      }
      className={cn(
        'inline-flex max-w-full items-center gap-1.5 align-middle',
        'min-h-6 rounded-full border border-border-strong bg-paper-200',
        'py-0 pl-1.5 pr-2 text-text-primary no-underline',
        'hover:border-accent hover:no-underline',
        'focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent',
      )}
    >
      <span
        className={cn(
          'size-[7px] shrink-0 rounded-full',
          statusDotClass(status, tone),
        )}
        aria-hidden
      />
      <span className="font-mono text-xs text-accent">{ticketId}</span>
      <span className="max-w-[260px] truncate text-[13px] leading-[22px]">
        {title}
      </span>
    </a>
  );
}

/** Resolves a ticket ID to Option B chip; stays plain while loading or on 404. */
export function TicketReferenceChip({
  ticketId,
  children,
}: {
  ticketId: string;
  children: ReactNode;
}) {
  const { data, isSuccess } = useTicket(ticketId, { retry: false });

  if (!isSuccess || !data) return <>{children}</>;

  return (
    <ResolvedTicketChip
      ticketId={ticketId}
      title={data.title}
      status={data.status}
      tone={data.substatusDisplay?.tone}
      statusTitle={data.substatusDisplay?.label ?? statusLabel(data.status)}
    />
  );
}
