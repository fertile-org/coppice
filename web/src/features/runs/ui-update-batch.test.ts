import { describe, expect, it, vi } from 'vitest';
import { createUiUpdateBatch, UI_UPDATE_BATCH_MS } from './ui-update-batch';

describe('createUiUpdateBatch', () => {
  it('groups updates inside the 55 ms window', () => {
    vi.useFakeTimers();
    const apply = vi.fn();
    const batch = createUiUpdateBatch(apply);
    batch.schedule();
    batch.schedule();
    batch.schedule();
    expect(apply).not.toHaveBeenCalled();
    vi.advanceTimersByTime(UI_UPDATE_BATCH_MS);
    expect(apply).toHaveBeenCalledTimes(1);
    vi.useRealTimers();
  });
});
