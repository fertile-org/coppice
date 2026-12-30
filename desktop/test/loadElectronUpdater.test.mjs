import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import test from 'node:test';

import {
  ELECTRON_UPDATER_LOAD_ERROR,
  loadElectronUpdaterAutoUpdater,
  resolveAutoUpdater,
} from '../src/loadElectronUpdater.mjs';

const require = createRequire(import.meta.url);
const here = dirname(fileURLToPath(import.meta.url));
const fixturePath = join(here, 'fixtures', 'lazy-auto-updater.cjs');

test('electron-updater exposes autoUpdater as a lazy CJS getter that ESM named import misses', async () => {
  const cjs = require('electron-updater');
  const descriptor = Object.getOwnPropertyDescriptor(cjs, 'autoUpdater');
  assert.equal(typeof descriptor?.get, 'function');

  const ns = await import('electron-updater');
  assert.equal(ns.autoUpdater, undefined, 'named ESM import must not be trusted');
  assert.equal(typeof Object.getOwnPropertyDescriptor(ns.default, 'autoUpdater')?.get, 'function');
});

test('the production loader reads a lazy getter export the same way electron-updater does', async () => {
  const ns = await import(pathToFileURL(fixturePath).href);
  assert.equal(ns.autoUpdater, undefined, 'named ESM import misses the lazy getter');

  const autoUpdater = loadElectronUpdaterAutoUpdater({
    requireImpl: require,
    moduleId: fixturePath,
  });
  assert.equal(typeof autoUpdater.setFeedURL, 'function');
  assert.equal(typeof autoUpdater.checkForUpdates, 'function');
});

test('the loader throws a clear error when autoUpdater is missing', () => {
  assert.throws(
    () =>
      loadElectronUpdaterAutoUpdater({
        requireImpl: () => ({}),
        moduleId: 'electron-updater',
      }),
    { message: ELECTRON_UPDATER_LOAD_ERROR },
  );
  assert.equal(resolveAutoUpdater({ autoUpdater: undefined }), null);
});

test('main.mjs loads electron-updater through the CJS helper', () => {
  const main = readFileSync(join(here, '..', 'main.mjs'), 'utf8');
  assert.match(main, /loadElectronUpdaterAutoUpdater/);
  assert.doesNotMatch(main, /const \{ autoUpdater \} = await import\('electron-updater'\)/);
});
