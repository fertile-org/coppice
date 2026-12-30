import { createRequire } from 'node:module';

const requireFromHere = createRequire(import.meta.url);

export const ELECTRON_UPDATER_LOAD_ERROR =
  'electron-updater did not export autoUpdater with setFeedURL and checkForUpdates';

function isAutoUpdater(value) {
  return (
    value != null &&
    typeof value.setFeedURL === 'function' &&
    typeof value.checkForUpdates === 'function'
  );
}

/** Pick autoUpdater from a CJS or ESM module namespace. */
export function resolveAutoUpdater(mod) {
  const candidates = [mod?.autoUpdater, mod?.default?.autoUpdater, mod?.default, mod];
  for (const candidate of candidates) {
    if (isAutoUpdater(candidate)) return candidate;
  }
  return null;
}

/**
 * Load electron-updater the way the packaged ESM main process must.
 * Named ESM import misses autoUpdater because the package exposes it as a
 * lazy CJS getter, which Node's named-export detection does not copy.
 */
export function loadElectronUpdaterAutoUpdater({
  requireImpl = requireFromHere,
  moduleId = 'electron-updater',
} = {}) {
  let loaded;
  try {
    loaded = requireImpl(moduleId);
  } catch (error) {
    const detail = error?.message || String(error || 'unknown error');
    throw new Error(`Could not load electron-updater: ${detail}`);
  }
  const autoUpdater = resolveAutoUpdater(loaded);
  if (!autoUpdater) {
    throw new Error(ELECTRON_UPDATER_LOAD_ERROR);
  }
  return autoUpdater;
}
