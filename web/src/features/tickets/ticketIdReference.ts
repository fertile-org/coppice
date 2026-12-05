/** Link URL scheme TicketMarkdown turns into a ticket chip. */
export const TICKET_REFERENCE_URL_PREFIX = 'coppice-ticket:';

const TICKET_ID_RE = /(?<![0-9a-z])([0-9a-z]{12})(?![0-9a-z])/g;

/** Exactly 12 lowercase `[0-9a-z]` with at least one digit (skips words like `verification`). */
export function isTicketIdCandidate(value: string): boolean {
  return /^[0-9a-z]{12}$/.test(value) && /\d/.test(value);
}

export interface ProseTicketIdMatch {
  start: number;
  end: number;
  id: string;
}

/** Ticket-ID candidates in prose (not inside words / longer alphanumerics). */
export function findProseTicketIds(text: string): ProseTicketIdMatch[] {
  const matches: ProseTicketIdMatch[] = [];
  for (const match of text.matchAll(TICKET_ID_RE)) {
    const id = match[1];
    if (!id || !/\d/.test(id)) continue;
    const start = match.index ?? 0;
    matches.push({ start, end: start + id.length, id });
  }
  return matches;
}

export function ticketDeepLinkPath(ticketId: string): string {
  return `/tickets/${ticketId}`;
}
