import { describe, expect, it } from 'vitest';
import {
  findProseTicketIds,
  isTicketIdCandidate,
} from './ticketIdReference';

describe('isTicketIdCandidate', () => {
  it('accepts 12-char lowercase ids with a digit', () => {
    expect(isTicketIdCandidate('h7qc6q5l235m')).toBe(true);
    expect(isTicketIdCandidate('zz00zz00zz00')).toBe(true);
  });

  it('rejects words without a digit and wrong lengths', () => {
    expect(isTicketIdCandidate('verification')).toBe(false);
    expect(isTicketIdCandidate('abcdefghijkl')).toBe(false);
    expect(isTicketIdCandidate('h7qc6q5l235')).toBe(false);
    expect(isTicketIdCandidate('H7qc6q5l235m')).toBe(false);
  });
});

describe('findProseTicketIds', () => {
  it('finds bare ids and skips unknown words', () => {
    const text = 'Park until h7qc6q5l235m and verification; also `xtm5odik3m3a`.';
    expect(findProseTicketIds(text).map((m) => m.id)).toEqual([
      'h7qc6q5l235m',
      'xtm5odik3m3a',
    ]);
  });

  it('does not match ids glued to surrounding alphanumerics', () => {
    expect(findProseTicketIds('xh7qc6q5l235m')).toEqual([]);
    expect(findProseTicketIds('h7qc6q5l235mx')).toEqual([]);
  });
});
