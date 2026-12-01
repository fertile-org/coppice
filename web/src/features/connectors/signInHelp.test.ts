import { describe, expect, it } from 'vitest';
import {
  connectorLooksSignedIn,
  signInDialogBody,
  signInDialogTitle,
  signedOutConnectorName,
  signedOutMessage,
} from './signInHelp';

describe('signedOutConnectorName', () => {
  it('reads the ticket / health message', () => {
    expect(
      signedOutConnectorName(
        'Cursor is signed out. Its sign-in may have expired.',
      ),
    ).toBe('Cursor');
  });

  it('reads the models-list log line', () => {
    expect(
      signedOutConnectorName(
        "Can't list Cursor's models because it's signed out.",
      ),
    ).toBe('Cursor');
  });

  it('ignores turned-off copy', () => {
    expect(
      signedOutConnectorName(
        'Cursor is turned off. Turn it on in System → Connectors, or switch this agent to another connector.',
      ),
    ).toBeNull();
  });
});

describe('signed-out copy', () => {
  it('matches the approved design wording', () => {
    expect(signedOutMessage('Cursor')).toBe(
      'Cursor is signed out. Its sign-in may have expired.',
    );
    expect(signInDialogTitle('Cursor')).toBe('Sign in to Cursor again');
    expect(signInDialogBody('Cursor')).toContain("don't need to restart Coppice");
  });
});

describe('connectorLooksSignedIn', () => {
  it('treats enabled or ready/found as signed in for stale healthDetail', () => {
    expect(connectorLooksSignedIn({ enabled: true, readiness: 'found_not_signed_in' })).toBe(
      true,
    );
    expect(connectorLooksSignedIn({ enabled: false, readiness: 'ready' })).toBe(true);
    expect(connectorLooksSignedIn({ enabled: false, readiness: 'found' })).toBe(true);
    expect(
      connectorLooksSignedIn({ enabled: false, readiness: 'found_not_signed_in' }),
    ).toBe(false);
    expect(connectorLooksSignedIn(undefined)).toBe(false);
  });
});
