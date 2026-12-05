/** Docs base — keep in sync with web `DOCS_URL`. */
export const DOCS_URL = 'https://getcoppice.app/docs';

export const MENU_PATHS = {
  about: '/help/about',
  shortcuts: '/help/shortcuts',
};

/**
 * Build the desktop application menu template.
 * Roles keep copy/paste and reload. Help navigates without reloading the SPA.
 *
 * @param {{
 *   isMac: boolean,
 *   openDocs: () => void,
 *   navigate: (path: string) => void,
 * }} opts
 */
export function buildApplicationMenuTemplate({ isMac, openDocs, navigate }) {
  const aboutItem = {
    label: 'About Coppice',
    click: () => navigate(MENU_PATHS.about),
  };
  const helpSubmenu = [
    {
      label: 'Documentation',
      click: () => openDocs(),
    },
    {
      label: 'Keyboard shortcuts',
      click: () => navigate(MENU_PATHS.shortcuts),
    },
    { type: 'separator' },
    aboutItem,
  ];

  /** @type {import('electron').MenuItemConstructorOptions[]} */
  const template = [];

  if (isMac) {
    template.push({
      label: 'Coppice',
      submenu: [
        aboutItem,
        { type: 'separator' },
        { role: 'services' },
        { type: 'separator' },
        { role: 'hide' },
        { role: 'hideOthers' },
        { role: 'unhide' },
        { type: 'separator' },
        { role: 'quit' },
      ],
    });
  }

  template.push(
    {
      label: 'File',
      submenu: [isMac ? { role: 'close' } : { role: 'quit' }],
    },
    {
      label: 'Edit',
      submenu: [
        { role: 'undo' },
        { role: 'redo' },
        { type: 'separator' },
        { role: 'cut' },
        { role: 'copy' },
        { role: 'paste' },
        ...(isMac
          ? [{ role: 'pasteAndMatchStyle' }, { role: 'delete' }, { role: 'selectAll' }]
          : [{ role: 'delete' }, { type: 'separator' }, { role: 'selectAll' }]),
      ],
    },
    {
      label: 'View',
      submenu: [
        { role: 'reload' },
        { role: 'forceReload' },
        { role: 'toggleDevTools' },
        { type: 'separator' },
        { role: 'resetZoom' },
        { role: 'zoomIn' },
        { role: 'zoomOut' },
        { type: 'separator' },
        { role: 'togglefullscreen' },
      ],
    },
    {
      label: 'Window',
      submenu: [
        { role: 'minimize' },
        { role: 'zoom' },
        ...(isMac
          ? [{ type: 'separator' }, { role: 'front' }]
          : [{ role: 'close' }]),
      ],
    },
    {
      label: 'Help',
      submenu: helpSubmenu,
    },
  );

  return template;
}
