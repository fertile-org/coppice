/** Parse and format signed-out connector messages for ticket + agent UI. */

const SIGNED_OUT_MESSAGE =
  /^(.+) is signed out\. Its sign-in may have expired\.$/;

const SIGNED_OUT_MODELS_LOG =
  /^Can't list (.+)'s models because it's signed out\.$/;

export function signedOutConnectorName(
  message: string | null | undefined,
): string | null {
  const trimmed = message?.trim();
  if (!trimmed) return null;
  return (
    trimmed.match(SIGNED_OUT_MESSAGE)?.[1] ??
    trimmed.match(SIGNED_OUT_MODELS_LOG)?.[1] ??
    null
  );
}

/** Live connectors list already says this CLI can run — ignore stale healthDetail. */
export function connectorLooksSignedIn(connector: {
  enabled?: boolean;
  readiness?: string | null;
} | null | undefined): boolean {
  if (!connector) return false;
  return (
    connector.enabled === true ||
    connector.readiness === 'ready' ||
    connector.readiness === 'found'
  );
}

export function signedOutMessage(displayName: string): string {
  return `${displayName} is signed out. Its sign-in may have expired.`;
}

export function signInDialogTitle(displayName: string): string {
  return `Sign in to ${displayName} again`;
}

export function signInDialogBody(displayName: string): string {
  return `${displayName}'s sign-in has expired or you signed out. Run this command in a terminal and finish signing in. You don't need to restart Coppice.`;
}

export function signInDialogWaiting(): string {
  return "When you're done, click Check again.";
}

export function signInDialogChecking(displayName: string): string {
  return `Checking ${displayName}…`;
}

export function signInDialogReady(displayName: string): string {
  return `${displayName} is signed in. You can run the agent now.`;
}

export function signInDialogStillOut(displayName: string): string {
  return `${displayName} is still signed out. Finish the command, then try Check again.`;
}
