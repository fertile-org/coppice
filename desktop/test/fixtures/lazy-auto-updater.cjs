'use strict';

// Same export shape as electron-updater: autoUpdater is a lazy getter, not a
// value assigned onto module.exports at load time.
let loaded;

function doLoadAutoUpdater() {
  loaded = {
    setFeedURL() {},
    checkForUpdates() {
      return Promise.resolve(null);
    },
    quitAndInstall() {},
  };
  return loaded;
}

Object.defineProperty(exports, 'autoUpdater', {
  enumerable: true,
  get: () => loaded || doLoadAutoUpdater(),
});
