import { useMemo, useState } from 'react';
import { useSearchParams } from 'react-router-dom';
import { Button } from '../../components/ui/button';
import { Combobox } from '../../components/ui/combobox';
import { parseApiErrorMessage } from '../../lib/api';
import { BOARD_COLUMNS } from '../board/columns';
import { useTickets, type Ticket } from '../board/useTickets';
import { shortTicketRef } from './dependencyWait';
import {
  useAddDependency,
  useRemoveDependency,
  useTicketDependencies,
} from './useTicketDependencies';

const EMPTY_COPY = 'No dependencies. This ticket can start any time.';
const LOAD_ERROR = "Couldn't load dependencies. Try again.";

function statusLabel(status: string | undefined): string {
  if (!status) return 'Waiting';
  return BOARD_COLUMNS.find((column) => column.status === status)?.label ?? 'Waiting';
}

interface TicketDependenciesSectionProps {
  ticket: Ticket;
}

export function TicketDependenciesSection({
  ticket,
}: TicketDependenciesSectionProps) {
  const [, setSearchParams] = useSearchParams();
  const deps = useTicketDependencies(ticket.id);
  const addDep = useAddDependency(ticket.id, ticket.boardId);
  const removeDep = useRemoveDependency(ticket.id, ticket.boardId);
  const boardTickets = useTickets(ticket.boardId);
  const [adding, setAdding] = useState(false);
  const [pickerValue, setPickerValue] = useState('');
  const [inlineError, setInlineError] = useState<string | null>(null);

  const linkedIds = useMemo(
    () => new Set((deps.data ?? []).map((link) => link.id)),
    [deps.data],
  );

  const options = useMemo(() => {
    const tickets = boardTickets.data ?? [];
    return tickets
      .filter((other) => other.id !== ticket.id && !linkedIds.has(other.id))
      .map((other) => ({
        value: other.id,
        label: other.title,
        hint: shortTicketRef(other.id),
        description: statusLabel(other.status),
      }));
  }, [boardTickets.data, linkedIds, ticket.id]);

  const statusById = useMemo(() => {
    const map = new Map<string, string>();
    for (const other of boardTickets.data ?? []) {
      map.set(other.id, other.status);
    }
    return map;
  }, [boardTickets.data]);

  async function handleAdd(dependsOnTicketId: string) {
    if (!dependsOnTicketId) return;
    setInlineError(null);
    setPickerValue(dependsOnTicketId);
    try {
      await addDep.mutateAsync(dependsOnTicketId);
      setPickerValue('');
      setAdding(false);
    } catch (err) {
      setInlineError(parseApiErrorMessage(err, 'Unable to add dependency.'));
    }
  }

  async function handleRemove(dependsOnTicketId: string) {
    setInlineError(null);
    try {
      await removeDep.mutateAsync(dependsOnTicketId);
    } catch (err) {
      setInlineError(parseApiErrorMessage(err, 'Unable to remove dependency.'));
    }
  }

  const links = deps.data ?? [];
  const busy = addDep.isPending || removeDep.isPending;
  const isArchived = Boolean(ticket.archivedAt);

  return (
    <section className="border-t border-border pt-6" data-testid="ticket-dependencies">
      <h3 className="mb-4 font-display text-base font-semibold tracking-tight text-text-primary">
        Depends on
      </h3>

      {deps.isError ? (
        <div className="space-y-3">
          <p className="font-body text-sm text-text-secondary">{LOAD_ERROR}</p>
          <Button
            type="button"
            variant="secondary"
            onClick={() => void deps.refetch()}
          >
            Try again
          </Button>
        </div>
      ) : deps.isLoading ? (
        <p className="font-body text-sm text-text-muted">Loading dependencies…</p>
      ) : links.length === 0 ? (
        <p className="mb-3 font-body text-sm text-text-secondary">{EMPTY_COPY}</p>
      ) : (
        <ul className="mb-3 space-y-2">
          {links.map((link) => (
            <li
              key={link.id}
              className="flex min-h-11 items-center justify-between gap-3 rounded-md border border-border bg-surface px-3 py-2"
            >
              <button
                type="button"
                onClick={() => setSearchParams({ ticket: link.id })}
                className="min-w-0 flex-1 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent focus-visible:ring-offset-2"
              >
                <span className="font-mono text-xs text-accent">
                  {shortTicketRef(link.id)}
                </span>{' '}
                <span className="font-body text-sm font-medium text-text-primary">
                  {link.title}
                </span>
              </button>
              <span className="flex shrink-0 items-center gap-2">
                {link.met ? (
                  <span className="font-body text-xs text-success">Merged</span>
                ) : (
                  <span className="font-body text-xs text-warning">
                    {statusLabel(statusById.get(link.id))}
                  </span>
                )}
                {!isArchived && (
                  <Button
                    type="button"
                    variant="ghost"
                    className="px-2 py-1 text-xs"
                    disabled={busy}
                    aria-label={`Remove dependency ${shortTicketRef(link.id)}`}
                    onClick={() => void handleRemove(link.id)}
                  >
                    Remove
                  </Button>
                )}
              </span>
            </li>
          ))}
        </ul>
      )}

      {inlineError && (
        <p className="mb-3 rounded-md border border-danger-muted bg-danger-muted/40 px-3 py-2 font-body text-sm text-danger">
          {inlineError}
        </p>
      )}

      {!isArchived && !deps.isError && (
        <div className="flex flex-wrap items-center gap-2">
          {adding ? (
            <div className="min-w-[16rem] flex-1">
              <Combobox
                value={pickerValue || null}
                onValueChange={(value) => void handleAdd(value)}
                options={options}
                placeholder="Search tickets on this board"
                searchPlaceholder="Search tickets on this board"
                emptyText="No matching tickets"
                aria-label="Add dependency"
                searchable
                disabled={busy}
              />
            </div>
          ) : (
            <Button
              type="button"
              variant="secondary"
              disabled={busy || deps.isLoading}
              onClick={() => {
                setInlineError(null);
                setAdding(true);
              }}
            >
              Add dependency
            </Button>
          )}
          {adding && (
            <Button
              type="button"
              variant="ghost"
              disabled={busy}
              onClick={() => {
                setAdding(false);
                setPickerValue('');
                setInlineError(null);
              }}
            >
              Cancel
            </Button>
          )}
        </div>
      )}
    </section>
  );
}
