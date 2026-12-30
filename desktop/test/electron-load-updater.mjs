import { app } from 'electron';
import { loadElectronUpdaterAutoUpdater } from '../src/loadElectronUpdater.mjs';

app.whenReady().then(async () => {
  try {
    const named = await import('electron-updater');
    if (named.autoUpdater != null) {
      console.error('named ESM import unexpectedly exposed autoUpdater');
      app.exit(1);
      return;
    }
    const autoUpdater = loadElectronUpdaterAutoUpdater();
    if (typeof autoUpdater.setFeedURL !== 'function' || typeof autoUpdater.checkForUpdates !== 'function') {
      console.error('autoUpdater is missing setFeedURL or checkForUpdates');
      app.exit(1);
      return;
    }
    console.log('autoUpdater ready');
    app.exit(0);
  } catch (error) {
    console.error(error?.stack || error);
    app.exit(1);
  }
});
