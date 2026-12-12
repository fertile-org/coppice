import { describe, expect, it } from 'vitest';
import {
  forceStartDialogCopy,
  isDependencyWaitMessage,
  shortTicketRef,
  waitingOnPillText,
  waitingOnPillTitle,
} from './dependencyWait';

describe('dependencyWait helpers', () => {
  it('formats short refs and pill copy', () => {
    expect(shortTicketRef('k3f9abcd1234')).toBe('#k3f9');
    expect(
      waitingOnPillText([
        { id: 'k3f9abcd1234', title: 'A' },
        { id: 'p2adzzzz9999', title: 'B' },
      ]),
    ).toBe('Waiting on #k3f9, #p2ad');
    expect(
      waitingOnPillTitle([{ id: 'k3f9abcd1234', title: 'Dependency table' }]),
    ).toBe('#k3f9 Dependency table');
  });

  it('detects server wait refusal prefixes only', () => {
    expect(
      isDependencyWaitMessage('This ticket is waiting on #k3f9 A.'),
    ).toBe(true);
    expect(
      isDependencyWaitMessage('Cannot start work while waiting on #k3f9 A.'),
    ).toBe(true);
    expect(isDependencyWaitMessage('That dependency would create a cycle.')).toBe(
      false,
    );
  });

  it('builds Force start dialog copy', () => {
    const copy = forceStartDialogCopy([
      { id: 'k3f9abcd1234', title: 'Dependency table' },
    ]);
    expect(copy.title).toBe('Start before #k3f9 merges?');
    expect(copy.description).toContain('#k3f9 Dependency table');
    expect(copy.description).toContain("isn't merged yet");
  });
});
