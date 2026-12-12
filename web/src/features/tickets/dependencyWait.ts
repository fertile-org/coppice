/** Short mono prefix for dependency pills and Force-start copy (~4 chars). */
export function shortTicketRef(id: string): string {
  return `#${id.slice(0, 4)}`;
}

export interface WaitingOnRef {
  id: string;
  title: string;
}

export function waitingOnPillText(waitingOn: WaitingOnRef[]): string {
  const refs = waitingOn.map((dep) => shortTicketRef(dep.id)).join(', ');
  return `Waiting on ${refs}`;
}

export function waitingOnPillTitle(waitingOn: WaitingOnRef[]): string {
  return waitingOn
    .map((dep) => `${shortTicketRef(dep.id)} ${dep.title}`)
    .join('\n');
}

/** Server copy prefixes from `server/src/copy/dependency.rs`. */
export function isDependencyWaitMessage(message: string): boolean {
  return (
    message.startsWith('This ticket is waiting on ') ||
    message.startsWith('Cannot start work while waiting on ')
  );
}

export function forceStartDialogCopy(waitingOn: WaitingOnRef[]): {
  title: string;
  description: string;
} {
  const first = waitingOn[0];
  const firstRef = first ? shortTicketRef(first.id) : '#…';
  const title =
    waitingOn.length <= 1
      ? `Start before ${firstRef} merges?`
      : `Start before ${waitingOn.length} dependencies merge?`;

  const names =
    waitingOn.length === 0
      ? 'unmet dependencies'
      : waitingOn
          .map((dep) => `${shortTicketRef(dep.id)} ${dep.title}`)
          .join(', ');

  return {
    title,
    description: `This ticket waits on ${names}, which isn't merged yet. Starting now can duplicate or conflict with that work. Coppice will note this on the ticket.`,
  };
}
