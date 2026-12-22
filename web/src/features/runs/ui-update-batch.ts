/** Group live console and chat UI updates so token streams do not repaint on every event. */
export const UI_UPDATE_BATCH_MS = 55;

export function createUiUpdateBatch(apply: () => void, intervalMs = UI_UPDATE_BATCH_MS) {
  let timer: ReturnType<typeof setTimeout> | null = null;

  const flush = () => {
    if (timer != null) {
      clearTimeout(timer);
      timer = null;
    }
    apply();
  };

  return {
    schedule() {
      if (timer != null) return;
      timer = setTimeout(() => {
        timer = null;
        apply();
      }, intervalMs);
    },
    flush,
    cancel() {
      if (timer != null) {
        clearTimeout(timer);
        timer = null;
      }
    },
  };
}
