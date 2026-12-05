/**
 * Agent browser: WebContentsViews on a persistent partition, separate from the
 * app window session. SPA owns chrome; this module owns the overlay views.
 *
 * Pure helpers have no Electron import so desktop unit tests can load this file
 * under plain Node. `createAgentBrowser` needs WebContentsView + sessionModule.
 */

export const AGENT_BROWSER_PARTITION = 'persist:coppice-agent';

/** How long a Take over pause waits before the next bridge call fails. */
export const AGENT_BROWSER_PAUSE_WAIT_MS = 5 * 60 * 1000;

/** Keep the holder banner up between sequential tool calls. */
export const AGENT_BROWSER_HOLDER_IDLE_MS = 2000;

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
  /** @type {{ agentName: string, contextLabel: string, mode: string } | null} */
  let holder = null;
  let paused = false;
  let bridgeInFlight = 0;
  /** @type {ReturnType<typeof setTimeout> | null} */
  let holderIdleTimer = null;
  /** @type {Array<{ resolve: () => void, reject: (err: Error) => void, timer: ReturnType<typeof setTimeout> }>} */
  let pauseWaiters = [];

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

  function snapshotHolder() {
    return holder
      ? {
          agentName: holder.agentName,
          contextLabel: holder.contextLabel,
          mode: holder.mode,
        }
      : null;
  }

  function emitState() {
    send('coppice:agent-browser-state', {
      activeTabId: activeId,
      tabs: order.map((id) => snapshotTab(tabs.get(id))).filter(Boolean),
      holder: snapshotHolder(),
      paused,
    });
  }

  function normalizeHolder(input) {
    const agentName =
      typeof input?.agentName === 'string' && input.agentName.trim()
        ? input.agentName.trim()
        : 'Agent';
    const contextLabel =
      typeof input?.contextLabel === 'string' && input.contextLabel.trim()
        ? input.contextLabel.trim()
        : 'chat';
    return { agentName, contextLabel, mode: 'read only' };
  }

  function clearHolderIdleTimer() {
    if (holderIdleTimer) {
      clearTimeout(holderIdleTimer);
      holderIdleTimer = null;
    }
  }

  function scheduleHolderClear() {
    clearHolderIdleTimer();
    if (paused || bridgeInFlight > 0) return;
    holderIdleTimer = setTimeout(() => {
      holderIdleTimer = null;
      if (paused || bridgeInFlight > 0) return;
      if (!holder) return;
      holder = null;
      emitState();
    }, AGENT_BROWSER_HOLDER_IDLE_MS);
  }

  /**
   * Block until Hand back, or reject with a message containing `paused by user`.
   * @param {number} [timeoutMs]
   */
  function waitWhilePaused(timeoutMs = AGENT_BROWSER_PAUSE_WAIT_MS) {
    if (!paused) return Promise.resolve();
    return new Promise((resolve, reject) => {
      const entry = {
        resolve: () => {
          clearTimeout(entry.timer);
          resolve();
        },
        reject: (err) => {
          clearTimeout(entry.timer);
          reject(err);
        },
        timer: setTimeout(() => {
          pauseWaiters = pauseWaiters.filter((w) => w !== entry);
          reject(new Error('paused by user'));
        }, timeoutMs),
      };
      pauseWaiters.push(entry);
    });
  }

  function takeOver() {
    paused = true;
    clearHolderIdleTimer();
    emitState();
    return getState();
  }

  function handBack() {
    paused = false;
    const waiters = pauseWaiters;
    pauseWaiters = [];
    for (const waiter of waiters) waiter.resolve();
    if (bridgeInFlight === 0) scheduleHolderClear();
    else emitState();
    return getState();
  }

  /** Admit a bridge call after the pause gate: set/keep holder, bump in-flight. */
  function beginBridgeCall(holderInput) {
    clearHolderIdleTimer();
    holder = normalizeHolder(holderInput);
    bridgeInFlight += 1;
    emitState();
  }

  function endBridgeCall() {
    bridgeInFlight = Math.max(0, bridgeInFlight - 1);
    scheduleHolderClear();
  }

  /** Select the tab a bridge op drives so the live view matches. */
  function selectDrivenTab(tab) {
    if (!tab || activeId === tab.id) return;
    activeId = tab.id;
    layoutActive();
    emitState();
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

  /**
   * Load a URL on an agent-partition tab and wait for load (or timeout).
   * Uses webContents.loadURL's promise so fast loads cannot finish before a
   * did-stop-loading listener is attached.
   */
  async function navigateAndWait(url, { tabId = null, timeoutMs = 30000 } = {}) {
    const target = normalizeAgentUrl(url);
    if (!target) throw new Error('Enter an http(s) address.');

    let tab;
    if (tabId) {
      tab = resolveTab(tabId);
    } else if (activeId && tabs.has(activeId)) {
      tab = resolveTab(activeId);
    } else {
      // Blank shell first so we can await the real navigation below.
      const created = createTab('about:blank', { select: true });
      tab = tabs.get(created.id);
    }

    selectDrivenTab(tab);
    tab.error = null;
    const wc = tab.view.webContents;
    const loadPromise = Promise.resolve(wc.loadURL(target)).then(() => {
      if (tab.error) throw new Error(tab.error);
      tab.url = wc.getURL() || target;
      syncNavFlags(tab);
      emitState();
      layoutActive();
      return snapshotTab(tab);
    });

    emitState();
    layoutActive();

    let timer;
    try {
      return await Promise.race([
        loadPromise,
        new Promise((_, reject) => {
          timer = setTimeout(
            () => reject(new Error(`Navigate timed out after ${timeoutMs}ms`)),
            timeoutMs,
          );
        }),
      ]);
    } finally {
      clearTimeout(timer);
    }
  }

  /** Accessibility / text snapshot via CDP; attach/detach per call. */
  async function accessibilitySnapshot({ tabId = null } = {}) {
    const tab = resolveTab(tabId);
    selectDrivenTab(tab);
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
    selectDrivenTab(tab);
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
      holder: snapshotHolder(),
      paused,
    };
  }

  async function clearData(options = {}) {
    return clearAgentBrowserData(agentSession(), options);
  }

  function destroyAll() {
    hide();
    clearHolderIdleTimer();
    const waiters = pauseWaiters;
    pauseWaiters = [];
    for (const waiter of waiters) {
      waiter.reject(new Error('agent browser closed'));
    }
    for (const tab of [...tabs.values()]) {
      destroyTab(tab);
    }
    order = [];
    activeId = null;
    holder = null;
    paused = false;
    bridgeInFlight = 0;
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
    takeOver,
    handBack,
    waitWhilePaused,
    beginBridgeCall,
    endBridgeCall,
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
