import { continueRender, delayRender } from 'remotion';
import { useEffect, useRef, useState } from 'react';

export function useDocsReady(label: string, check: () => boolean, setup?: () => void) {
  const [handle] = useState(() => delayRender(label));
  const [done, setDone] = useState(false);
  const checkRef = useRef(check);
  const setupRef = useRef(setup);
  checkRef.current = check;
  setupRef.current = setup;

  useEffect(() => {
    let cancelled = false;
    let frames = 0;
    const tick = () => {
      if (cancelled) return;
      setupRef.current?.();
      frames += 1;
      if (checkRef.current() || frames > 120) {
        setDone(true);
        return;
      }
      requestAnimationFrame(tick);
    };
    tick();
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    if (done) continueRender(handle);
  }, [done, handle]);
}

export function clickNamed(name: string) {
  const button = [...document.querySelectorAll('button')].find(
    (node) => (node.textContent ?? '').trim() === name || node.getAttribute('aria-label') === name,
  );
  if (button instanceof HTMLElement) button.click();
}

export function clickRowEdit(role: string) {
  const row = document.querySelector(`[aria-label="Edit ${role}"]`);
  const button = row
    ? [...row.querySelectorAll('button')].find((node) => (node.textContent ?? '').trim() === 'Edit')
    : null;
  if (button instanceof HTMLElement) button.click();
}

export function scrollDialogTo(id: string) {
  const node = document.getElementById(id);
  const dialog = node?.closest('[role="dialog"]');
  if (!(node instanceof HTMLElement) || !(dialog instanceof HTMLElement)) return;
  const dialogRect = dialog.getBoundingClientRect();
  const nodeRect = node.getBoundingClientRect();
  dialog.scrollTop += nodeRect.top - dialogRect.top - 72;
}

export function clickTab(name: string) {
  const tab = [...document.querySelectorAll('[role="tab"]')].find(
    (node) => (node.textContent ?? '').trim() === name,
  );
  if (tab instanceof HTMLElement) tab.click();
}
