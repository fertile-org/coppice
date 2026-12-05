import type { MouseEvent } from 'react';
import type { NavigateFunction } from 'react-router-dom';
import { isDesktopShell } from '../../lib/desktop';

/** True for Cmd/Ctrl/Shift/Alt or non-primary button (middle-click). */
export function isModifiedClick(event: MouseEvent): boolean {
  return (
    event.metaKey ||
    event.ctrlKey ||
    event.shiftKey ||
    event.altKey ||
    event.button !== 0
  );
}

/**
 * Plain click → in-app navigate. Modified clicks in the browser keep the
 * anchor default (new tab). Desktop always navigates in-app so the shell
 * does not `loadURL` the main window.
 */
export function handleInAppLinkClick(
  event: MouseEvent<HTMLAnchorElement>,
  href: string,
  navigate: NavigateFunction,
): void {
  if (isDesktopShell()) {
    event.preventDefault();
    navigate(href);
    return;
  }
  if (isModifiedClick(event)) return;
  event.preventDefault();
  navigate(href);
}
