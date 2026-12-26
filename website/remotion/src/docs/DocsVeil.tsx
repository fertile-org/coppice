import { createPortal } from 'react-dom';

/** Covers portaled drawers and dialogs. Opacity comes from the frame clock. */
export function DocsVeil({ opacity }: { opacity: number }) {
  if (typeof document === 'undefined') return null;
  return createPortal(
    <div
      aria-hidden="true"
      style={{
        position: 'fixed',
        inset: 0,
        background: '#09090b',
        opacity,
        pointerEvents: 'none',
        zIndex: 200,
      }}
    />,
    document.body,
  );
}
