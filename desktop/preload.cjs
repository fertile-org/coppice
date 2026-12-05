const { contextBridge, ipcRenderer } = require('electron');

contextBridge.exposeInMainWorld('coppiceDesktop', {
  pickDirectory: () => ipcRenderer.invoke('coppice:pick-directory'),
  appInfo: () => ipcRenderer.invoke('coppice:app-info'),
  getUpdateInfo: () => ipcRenderer.invoke('coppice:update-info'),
  onUpdateInfo: (listener) => {
    const wrapped = (_event, info) => listener(info);
    ipcRenderer.on('coppice:update-info', wrapped);
    return () => ipcRenderer.removeListener('coppice:update-info', wrapped);
  },
  onNavigate: (listener) => {
    const wrapped = (_event, path) => listener(path);
    ipcRenderer.on('coppice:navigate', wrapped);
    return () => ipcRenderer.removeListener('coppice:navigate', wrapped);
  },
  getUpdateSettings: () => ipcRenderer.invoke('coppice:update-settings-get'),
  setUpdateSettings: (settings) => ipcRenderer.invoke('coppice:update-settings-set', settings),
  checkForUpdates: () => ipcRenderer.invoke('coppice:check-for-updates'),
  restartToUpdate: () => ipcRenderer.invoke('coppice:restart-to-update'),
  moveToApplications: () => ipcRenderer.invoke('coppice:move-to-applications'),
  platform: process.platform,
  showItemInFolder: (filePath) => ipcRenderer.invoke('coppice:show-item-in-folder', filePath),
  agentBrowser: {
    getState: () => ipcRenderer.invoke('coppice:agent-browser-state'),
    createTab: (url) => ipcRenderer.invoke('coppice:agent-browser-create-tab', url),
    closeTab: (tabId) => ipcRenderer.invoke('coppice:agent-browser-close-tab', tabId),
    selectTab: (tabId) => ipcRenderer.invoke('coppice:agent-browser-select-tab', tabId),
    navigate: (tabId, url) => ipcRenderer.invoke('coppice:agent-browser-navigate', tabId, url),
    goBack: (tabId) => ipcRenderer.invoke('coppice:agent-browser-back', tabId),
    goForward: (tabId) => ipcRenderer.invoke('coppice:agent-browser-forward', tabId),
    reload: (tabId) => ipcRenderer.invoke('coppice:agent-browser-reload', tabId),
    setBounds: (bounds) => ipcRenderer.invoke('coppice:agent-browser-set-bounds', bounds),
    show: () => ipcRenderer.invoke('coppice:agent-browser-show'),
    hide: () => ipcRenderer.invoke('coppice:agent-browser-hide'),
    clearData: (options) => ipcRenderer.invoke('coppice:agent-browser-clear-data', options),
    takeOver: () => ipcRenderer.invoke('coppice:agent-browser-take-over'),
    handBack: () => ipcRenderer.invoke('coppice:agent-browser-hand-back'),
    onState: (listener) => {
      const wrapped = (_event, state) => listener(state);
      ipcRenderer.on('coppice:agent-browser-state', wrapped);
      return () => ipcRenderer.removeListener('coppice:agent-browser-state', wrapped);
    },
  },
});
