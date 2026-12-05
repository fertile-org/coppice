import { useRef, useState } from 'react';
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from '../../components/ui/popover';
import type { PlanSource } from './planCitations';

/** Superscript `[n]` with hover/tap popover (design option A). */
export function PlanCitation({
  n,
  source,
}: {
  n: number;
  source: PlanSource | undefined;
}) {
  const [open, setOpen] = useState(false);
  const closeTimer = useRef<ReturnType<typeof setTimeout> | null>(null);

  const clearClose = () => {
    if (closeTimer.current) {
      clearTimeout(closeTimer.current);
      closeTimer.current = null;
    }
  };

  const openNow = () => {
    clearClose();
    setOpen(true);
  };

  const closeSoon = () => {
    clearClose();
    closeTimer.current = setTimeout(() => setOpen(false), 120);
  };

  const label = source
    ? [source.ref, source.finding].filter(Boolean).join(' · ')
    : `Missing source [${n}]`;

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <button
          type="button"
          className="mx-0.5 inline align-super font-body text-[0.7em] font-medium text-accent underline-offset-2 hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent focus-visible:ring-offset-1"
          aria-label={`Citation ${n}`}
          onMouseEnter={openNow}
          onMouseLeave={closeSoon}
          onFocus={openNow}
          onBlur={closeSoon}
        >
          [{n}]
        </button>
      </PopoverTrigger>
      <PopoverContent
        side="top"
        align="start"
        className="w-auto max-w-xs px-2.5 py-1.5 font-body text-xs text-text-secondary"
        onMouseEnter={openNow}
        onMouseLeave={closeSoon}
      >
        {label}
      </PopoverContent>
    </Popover>
  );
}
