/**
 * Agent browser: WebContentsViews on a persistent partition, separate from the
 * app window session. SPA owns chrome; this module owns the overlay views.
 *
 * Pure helpers have no Electron import so desktop unit tests can load this file
 * under plain Node. `createAgentBrowser` needs WebContentsView + sessionModule.
 */

export const AGENT_BROWSER_PARTITION = 'persist:coppice-agent';

const STORAGES = [
  'cookies',
  'filesystem',
  'indexdb',
  'localstorage',
  'shadercache',
  'serviceworkers',
  'cachestorage',
];

function parseUrl(value) {
  try {
    return new URL(value);
  } catch {
    return null;
  }
}

/** http(s) only — file/javascript/data stay out of the agent profile. */
export function isAllowedAgentUrl(url) {
  const parsed = parseUrl(url);
  return parsed?.protocol === 'http:' || parsed?.protocol === 'https:';
}

/**
 * Turn address-bar input into a loadable URL.
 * Empty → about:blank. Bare hosts get https://.
 */
export function normalizeAgentUrl(input) {
  const raw = typeof input === 'string' ? input.trim() : '';
  if (!raw || raw === 'about:blank') return 'about:blank';
  if (isAllowedAgentUrl(raw)) return raw;
  if (/^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(raw)) return null;
  const withScheme = `https://${raw}`;
  return isAllowedAgentUrl(withScheme) ? withScheme : null;
}

/** Origin string for clear-data, or null if the input is not a usable site. */
export function parseClearOrigin(input) {
  const normalized = normalizeAgentUrl(input);
  if (!normalized || normalized === 'about:blank') return null;
  return parseUrl(normalized)?.origin ?? null;
}

/** New window from an agent page: same-partition tab for http(s), else deny. */
export function agentWindowOpenAction(url) {
  return isAllowedAgentUrl(url) ? 'new-tab' : 'deny';
}

/**
 * Clear cookies/storage on the agent session. Never touch the default session.
 * @param {Electron.Session} ses
 * @param {{ origin?: string | null }} [options]
 */
export async function clearAgentBrowserData(ses, options = {}) {
  const origin =
    typeof options.origin === 'string' && options.origin.length > 0
      ? parseClearOrigin(options.origin)
      : null;
  if (typeof options.origin === 'string' && options.origin.trim() && !origin) {
    throw new Error('Enter a valid http(s) URL or origin.');
  }

  if (typeof ses.clearData === 'function') {
    if (origin) {
      await ses.clearData({ origins: [origin] });
    } else {
      await ses.clearData();
    }
    return { cleared: true, origin: origin ?? null };
  }

  if (origin) {
    await ses.clearStorageData({ origin, storages: STORAGES });
  } else {
    await ses.clearStorageData({ storages: STORAGES });
  }
  return { cleared: true, origin: origin ?? null };
}

function tabLabel(title, url) {
  const trimmed = typeof title === 'string' ? title.trim() : '';
  if (trimmed) return trimmed;
  if (url && url !== 'about:blank') {
    try {
      return new URL(url).hostname || url;
    } catch {
      return url;
    }
  }
  return 'New tab';
}

function roundBounds(bounds) {
  const x = Math.max(0, Math.round(Number(bounds?.x) || 0));
  const y = Math.max(0, Math.round(Number(bounds?.y) || 0));
  const width = Math.max(0, Math.round(Number(bounds?.width) || 0));
  const height = Math.max(0, Math.round(Number(bounds?.height) || 0));
  return { x, y, width, height };
}

/**
 * @param {object} deps
 * @param {new (options?: object) => import('electron').WebContentsView} deps.WebContentsView
 * @param {{ fromPartition: Function, defaultSession: object }} deps.sessionModule
 * @param {() => import('electron').BrowserWindow | null} deps.getWindow
 */
export function createAgentBrowser(deps) {
  const { WebContentsView, sessionModule, getWindow } = deps;
  if (!WebContentsView || !sessionModule) {
    throw new Error('createAgentBrowser requires WebContentsView and sessionModule');
  }

  /** @type {Map<string, { id: string, view: import('electron').WebContentsView, title: string, url: string, loading: boolean, error: string | null, canGoBack: boolean, canGoForward: boolean }>} */
  const tabs = new Map();
  let order = [];
  let activeId = null;
  let visible = false;
  let lastBounds = { x: 0, y: 0, width: 0, height: 0 };
  let tabSeq = 0;

  function agentSession() {
    return sessionModule.fromPartition(AGENT_BROWSER_PARTITION);
  }

  function send(channel, payload) {
    const win = getWindow?.();
    if (!win || win.isDestroyed() || win.webContents.isDestroyed()) return;
    try {
      win.webContents.send(channel, payload);
    } catch {
      /* window closing */
    }
  }

  function snapshotTab(tab) {
    return {
      id: tab.id,
      title: tabLabel(tab.title, tab.url),
      url: tab.url,
      loading: tab.loading,
      error: tab.error,
      canGoBack: tab.canGoBack,
      canGoForward: tab.canGoForward,
    };
  }

  function emitState() {
    send('coppice:agent-browser-state', {
      activeTabId: activeId,
      tabs: order.map((id) => snapshotTab(tabs.get(id))).filter(Boolean),
    });
  }

  function syncNavFlags(tab) {
    const wc = tab.view.webContents;
    if (wc.isDestroyed()) return;
    tab.canGoBack = wc.canGoBack();
    tab.canGoForward = wc.canGoForward();
  }

  function attachView(tab) {
    const win = getWindow?.();
    if (!win || win.isDestroyed()) return;
    const parent = win.contentView;
    if (!parent.getChildViews().includes(tab.view)) {
      parent.addChildView(tab.view);
    }
  }

  function detachView(tab) {
    const win = getWindow?.();
    if (!win || win.isDestroyed()) return;
    try {
      win.contentView.removeChildView(tab.view);
    } catch {
      /* already removed */
    }
  }

  function layoutActive() {
    const tab = activeId ? tabs.get(activeId) : null;
    if (!tab) return;
    const show =
      visible &&
      lastBounds.width > 0 &&
      lastBounds.height > 0 &&
      !tab.error &&
      tab.url !== 'about:blank';
    attachView(tab);
    tab.view.setBounds(lastBounds);
    if (typeof tab.view.setVisible === 'function') {
      tab.view.setVisible(show);
    }
    for (const other of tabs.values()) {
      if (other.id === tab.id) continue;
      if (typeof other.view.setVisible === 'function') {
        other.view.setVisible(false);
      }
      detachView(other);
    }
  }

  function destroyTab(tab) {
    detachView(tab);
    const wc = tab.view.webContents;
    if (!wc.isDestroyed()) {
      wc.close({ waitForBeforeUnload: false });
    }
    tabs.delete(tab.id);
  }

  function wireTab(tab) {
    const wc = tab.view.webContents;
    const refresh = () => {
      if (wc.isDestroyed()) return;
      tab.title = wc.getTitle() || tab.title;
      tab.url = wc.getURL() || tab.url;
      syncNavFlags(tab);
      emitState();
      layoutActive();
    };

    wc.on('page-title-updated', (_e, title) => {
      tab.title = title;
      emitState();
    });
    wc.on('did-navigate', (_e, url) => {
      tab.url = url;
      tab.error = null;
      syncNavFlags(tab);
      emitState();
      layoutActive();
    });
    wc.on('did-navigate-in-page', (_e, url) => {
      tab.url = url;
      syncNavFlags(tab);
      emitState();
    });
    wc.on('did-start-loading', () => {
      tab.loading = true;
      tab.error = null;
      emitState();
      layoutActive();
    });
    wc.on('did-stop-loading', () => {
      tab.loading = false;
      refresh();
    });
    wc.on('did-fail-load', (_e, errorCode, errorDescription, validatedURL, isMainFrame) => {
      if (!isMainFrame || errorCode === -3) return; // -3 = aborted
      tab.loading = false;
      tab.url = validatedURL || tab.url;
      tab.error = errorDescription || `Error ${errorCode}`;
      syncNavFlags(tab);
      emitState();
      layoutActive();
    });
    wc.setWindowOpenHandler(({ url }) => {
      if (agentWindowOpenAction(url) === 'new-tab') {
        createTab(url, { select: true });
      }
      return { action: 'deny' };
    });
    wc.on('will-navigate', (event, url) => {
      if (isAllowedAgentUrl(url) || url === 'about:blank') return;
      event.preventDefault();
    });
  }

  function createTab(url = 'about:blank', { select = true } = {}) {
    const target = normalizeAgentUrl(url) ?? 'about:blank';
    tabSeq += 1;
    const id = `ab-${Date.now().toString(36)}-${tabSeq}`;
    const view = new WebContentsView({
      webPreferences: {
        partition: AGENT_BROWSER_PARTITION,
        contextIsolation: true,
        nodeIntegration: false,
        sandbox: true,
      },
    });
    const tab = {
      id,
      view,
      title: '',
      url: target,
      loading: false,
      error: null,
      canGoBack: false,
      canGoForward: false,
    };
    tabs.set(id, tab);
    order.push(id);
    wireTab(tab);
    if (target !== 'about:blank') {
      void view.webContents.loadURL(target);
    } else {
      void view.webContents.loadURL('about:blank');
    }
    if (select) {
      activeId = id;
    }
    layoutActive();
    emitState();
    return snapshotTab(tab);
  }

  function selectTab(tabId) {
    if (!tabs.has(tabId)) return null;
    activeId = tabId;
    layoutActive();
    emitState();
    return snapshotTab(tabs.get(tabId));
  }

  function closeTab(tabId) {
    const tab = tabs.get(tabId);
    if (!tab) return getState();
    const index = order.indexOf(tabId);
    destroyTab(tab);
    order = order.filter((id) => id !== tabId);
    if (activeId === tabId) {
      activeId = order[Math.max(0, index - 1)] ?? order[0] ?? null;
    }
    layoutActive();
    emitState();
    return getState();
  }

  function navigate(tabId, url) {
    const tab = tabs.get(tabId);
    if (!tab) return null;
    const target = normalizeAgentUrl(url);
    if (!target) {
      throw new Error('Enter an http(s) address.');
    }
    tab.error = null;
    if (target === 'about:blank') {
      tab.url = 'about:blank';
      void tab.view.webContents.loadURL('about:blank');
    } else {
      void tab.view.webContents.loadURL(target);
    }
    emitState();
    layoutActive();
    return snapshotTab(tab);
  }

  function resolveTab(tabId) {
    const id = tabId ?? activeId;
    if (!id) throw new Error('No agent browser tab is open.');
    const tab = tabs.get(id);
    if (!tab) throw new Error(`Unknown agent tab: ${id}`);
    if (tab.view.webContents.isDestroyed()) throw new Error(`Agent tab ${id} is closed.`);
    return tab;
  }

  function waitForLoad(tab, timeoutMs) {
    const wc = tab.view.webContents;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        cleanup();
        reject(new Error(`Navigate timed out after ${timeoutMs}ms`));
      }, timeoutMs);

      function cleanup() {
        clearTimeout(timer);
        wc.removeListener('did-stop-loading', onStop);
        wc.removeListener('did-fail-load', onFail);
      }

      function onStop() {
        cleanup();
        if (tab.error) reject(new Error(tab.error));
        else resolve(snapshotTab(tab));
      }

      function onFail(_e, errorCode, errorDescription, _validatedURL, isMainFrame) {
        if (!isMainFrame || errorCode === -3) return;
        cleanup();
        reject(new Error(errorDescription || `Error ${errorCode}`));
      }

      wc.on('did-stop-loading', onStop);
      wc.on('did-fail-load', onFail);
    });
  }

  /**
   * Load a URL on an agent-partition tab and wait for load (or timeout).
   * Creates a tab when none is open / tabId is missing.
   */
  async function navigateAndWait(url, { tabId = null, timeoutMs = 30000 } = {}) {
    const target = normalizeAgentUrl(url);
    if (!target) throw new Error('Enter an http(s) address.');

    let tab;
    if (tabId) {
      tab = resolveTab(tabId);
      navigate(tab.id, target);
    } else if (activeId && tabs.has(activeId)) {
      tab = resolveTab(activeId);
      navigate(tab.id, target);
    } else {
      const created = createTab(target, { select: true });
      tab = tabs.get(created.id);
    }

    return waitForLoad(tab, timeoutMs);
  }

  /** Accessibility / text snapshot via CDP; attach/detach per call. */
  async function accessibilitySnapshot({ tabId = null } = {}) {
    const tab = resolveTab(tabId);
    const wc = tab.view.webContents;
    const dbg = wc.debugger;
    if (!dbg) throw new Error('Debugger is not available on this tab.');
    let attachedHere = false;
    try {
      if (!dbg.isAttached()) {
        dbg.attach('1.3');
        attachedHere = true;
      }
      const { nodes } = await dbg.sendCommand('Accessibility.getFullAXTree');
      return {
        tabId: tab.id,
        url: tab.url,
        title: tabLabel(tab.title, tab.url),
        text: formatAxTree(nodes),
      };
    } finally {
      if (attachedHere) {
        try {
          dbg.detach();
        } catch {
          /* already detached */
        }
      }
    }
  }

  /** PNG screenshot of an agent-partition tab via capturePage. */
  async function screenshot({ tabId = null } = {}) {
    const tab = resolveTab(tabId);
    const wc = tab.view.webContents;
    if (typeof wc.capturePage !== 'function') {
      throw new Error('capturePage is not available on this tab.');
    }
    const image = await wc.capturePage();
    const png = image.toPNG();
    return {
      tabId: tab.id,
      url: tab.url,
      title: tabLabel(tab.title, tab.url),
      mimeType: 'image/png',
      data: Buffer.from(png).toString('base64'),
    };
  }

  function goBack(tabId) {
    const tab = tabs.get(tabId);
    if (!tab || tab.view.webContents.isDestroyed()) return null;
    if (tab.view.webContents.canGoBack()) tab.view.webContents.goBack();
    return snapshotTab(tab);
  }

  function goForward(tabId) {
    const tab = tabs.get(tabId);
    if (!tab || tab.view.webContents.isDestroyed()) return null;
    if (tab.view.webContents.canGoForward()) tab.view.webContents.goForward();
    return snapshotTab(tab);
  }

  function reload(tabId) {
    const tab = tabs.get(tabId);
    if (!tab || tab.view.webContents.isDestroyed()) return null;
    tab.error = null;
    tab.view.webContents.reload();
    layoutActive();
    emitState();
    return snapshotTab(tab);
  }

  function setBounds(bounds) {
    lastBounds = roundBounds(bounds);
    layoutActive();
    return lastBounds;
  }

  function show() {
    visible = true;
    layoutActive();
  }

  function hide() {
    visible = false;
    for (const tab of tabs.values()) {
      if (typeof tab.view.setVisible === 'function') {
        tab.view.setVisible(false);
      }
      detachView(tab);
    }
  }

  function getState() {
    return {
      activeTabId: activeId,
      tabs: order.map((id) => snapshotTab(tabs.get(id))).filter(Boolean),
    };
  }

  async function clearData(options = {}) {
    return clearAgentBrowserData(agentSession(), options);
  }

  function destroyAll() {
    hide();
    for (const tab of [...tabs.values()]) {
      destroyTab(tab);
    }
    order = [];
    activeId = null;
    emitState();
  }

  /** Partition used by every agent tab — for isolation checks. */
  function partitionName() {
    return AGENT_BROWSER_PARTITION;
  }

  function defaultSession() {
    return sessionModule.defaultSession;
  }

  return {
    createTab,
    closeTab,
    selectTab,
    navigate,
    navigateAndWait,
    accessibilitySnapshot,
    screenshot,
    goBack,
    goForward,
    reload,
    setBounds,
    show,
    hide,
    getState,
    clearData,
    destroyAll,
    partitionName,
    agentSession,
    defaultSession,
    emitState,
  };
}

/** Flatten CDP AX nodes into indented text (role + name). */
export function formatAxTree(nodes) {
  if (!Array.isArray(nodes) || nodes.length === 0) return '';
  const byId = new Map();
  for (const node of nodes) {
    if (node && node.nodeId != null) byId.set(node.nodeId, node);
  }
  const childIds = new Set();
  for (const node of nodes) {
    for (const id of node?.childIds ?? []) childIds.add(id);
  }
  const roots = nodes.filter((n) => n?.nodeId != null && !childIds.has(n.nodeId));
  const lines = [];

  function walk(node, depth) {
    if (!node) return;
    const role = axProp(node, 'role') || node.role?.value || 'generic';
    const name = axProp(node, 'name') || node.name?.value || '';
    const value = axProp(node, 'value') || node.value?.value || '';
    const bits = [role];
    if (name) bits.push(`"${name}"`);
    if (value && value !== name) bits.push(`= ${value}`);
    lines.push(`${'  '.repeat(depth)}${bits.join(' ')}`);
    for (const id of node.childIds ?? []) {
      walk(byId.get(id), depth + 1);
    }
  }

  for (const root of roots.length ? roots : nodes.slice(0, 1)) {
    walk(root, 0);
  }
  return lines.join('\n');
}

function axProp(node, name) {
  const props = node?.properties;
  if (!Array.isArray(props)) return '';
  const hit = props.find((p) => p?.name === name);
  const v = hit?.value;
  if (v == null) return '';
  if (typeof v === 'object' && v.value != null) return String(v.value);
  return String(v);
}
