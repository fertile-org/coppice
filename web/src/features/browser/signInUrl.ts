const LOGIN_PATH = /(?:^|\/)(login|signin|sign-in|auth|sso)(?:\/|$)/i;

/** Open the site root when the stored path replaced a token with `redacted`. */
export function signInOpenUrl(stored: string): string {
  try {
    const url = new URL(stored);
    if (url.pathname.split('/').includes('redacted')) {
      return `${url.protocol}//${url.host}/`;
    }
    return stored;
  } catch {
    return stored;
  }
}

export function signInUrlWasRedacted(stored: string | null | undefined): boolean {
  if (!stored) return false;
  try {
    return new URL(stored).pathname.split('/').includes('redacted');
  } catch {
    return stored.includes('/redacted');
  }
}

/**
 * True when the open tab is still the requested host and looks like the login
 * page. A URL the bridge cannot read is not a login page.
 */
export function stillOnSignInPage(
  currentUrl: string | null | undefined,
  requestUrl: string | null | undefined,
): boolean {
  if (!currentUrl || !requestUrl) return false;
  let current: URL;
  let requested: URL;
  try {
    current = new URL(currentUrl);
    requested = new URL(requestUrl);
  } catch {
    return false;
  }
  if (current.host !== requested.host) return false;
  const currentPath = current.pathname.replace(/\/$/, '') || '/';
  const requestedPath = requested.pathname.replace(/\/$/, '') || '/';
  if (
    currentPath === requestedPath &&
    current.search === requested.search
  ) {
    return true;
  }
  return LOGIN_PATH.test(current.pathname);
}

export function hostsDiffer(left: string | null | undefined, right: string): boolean {
  try {
    if (!left) return true;
    return new URL(left).host !== new URL(right).host;
  } catch {
    return true;
  }
}
