import { describe, expect, it } from 'vitest';
import { hostsDiffer, signInOpenUrl, signInUrlWasRedacted, stillOnSignInPage } from './signInUrl';

describe('sign-in URLs', () => {
  it('opens the origin when a token was redacted', () => {
    expect(signInOpenUrl('https://example.com/login/redacted')).toBe('https://example.com/');
    expect(signInOpenUrl('http://leaflet.test:8099/app/redacted/inbox')).toBe(
      'http://leaflet.test:8099/',
    );
    expect(signInOpenUrl('https://example.com/login')).toBe('https://example.com/login');
    expect(signInUrlWasRedacted('https://example.com/login/redacted')).toBe(true);
    expect(signInUrlWasRedacted('https://example.com/login')).toBe(false);
  });

  it('notices a login page on the requested host', () => {
    expect(
      stillOnSignInPage('https://example.com/login', 'https://example.com/login'),
    ).toBe(true);
    expect(
      stillOnSignInPage('https://example.com/auth/start', 'https://example.com/inbox'),
    ).toBe(true);
    expect(
      stillOnSignInPage('https://example.com/home', 'https://example.com/login'),
    ).toBe(false);
    expect(
      stillOnSignInPage('https://other.test/login', 'https://example.com/login'),
    ).toBe(false);
    expect(stillOnSignInPage(null, 'https://example.com/login')).toBe(false);
  });

  it('treats a different host as a reason to navigate', () => {
    expect(hostsDiffer('https://other.test/home', 'https://example.com/')).toBe(true);
    expect(hostsDiffer('https://example.com/inbox', 'https://example.com/login')).toBe(false);
  });
});
