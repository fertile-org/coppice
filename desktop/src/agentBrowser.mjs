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

/**
 * Distinct cookie hosts from the agent partition (best-effort "logged in" list).
 * Strips a leading dot from cookie domains; skips empty values. Cap is applied by callers.
 * @param {Electron.Session} ses
 * @returns {Promise<string[]>}
 */
export async function listLoggedInHosts(ses) {
  if (!ses?.cookies?.get) return [];
  let cookies;
  try {
    cookies = await ses.cookies.get({});
  } catch {
    return [];
  }
  if (!Array.isArray(cookies)) return [];
  const hosts = [];
  for (const cookie of cookies) {
    const raw = typeof cookie?.domain === 'string' ? cookie.domain.trim() : '';
    if (!raw) continue;
    const host = raw.replace(/^\./, '').toLowerCase();
    if (
      !host ||
      host.startsWith('.') ||
      host.endsWith('.') ||
      host.includes('..') ||
      hosts.includes(host)
    ) {
      continue;
    }
    if (![...host].every((c) => /[a-z0-9.-]/.test(c))) continue;
    hosts.push(host);
  }
  return hosts;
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

/** @internal Screenshot highlight overlay element id. */
export const SCREENSHOT_OUTLINE_OVERLAY_ID = 'coppice-agent-screenshot-outline';

export const TYPED_FIELD_VALUE_MAX_LEN = 200;

/**
 * Optional screenshot bounds outline from bridge `{ x, y, width, height }`.
 * @param {unknown} outline
 * @returns {{ x: number, y: number, width: number, height: number } | null}
 */
export function normalizeScreenshotOutline(outline) {
  if (!outline || typeof outline !== 'object') return null;
  const x = Number(/** @type {{ x?: unknown }} */ (outline).x);
  const y = Number(/** @type {{ y?: unknown }} */ (outline).y);
  const width = Number(/** @type {{ width?: unknown }} */ (outline).width);
  const height = Number(/** @type {{ height?: unknown }} */ (outline).height);
  if (![x, y, width, height].every((n) => Number.isFinite(n))) return null;
  if (width <= 0 || height <= 0) return null;
  return {
    x: Math.round(x),
    y: Math.round(y),
    width: Math.round(width),
    height: Math.round(height),
  };
}

/**
 * JS snippet injected before capturePage to draw the audit outline.
 * @param {{ x: number, y: number, width: number, height: number }} bounds
 */
export function screenshotOutlineInjectScript(bounds) {
  const id = SCREENSHOT_OUTLINE_OVERLAY_ID;
  const { x, y, width, height } = bounds;
  return `(function(){var el=document.getElementById(${JSON.stringify(id)});if(!el){el=document.createElement("div");el.id=${JSON.stringify(id)};document.documentElement.appendChild(el);}el.style.cssText="position:fixed;pointer-events:none;z-index:2147483647;border:3px dashed #c2410c;box-sizing:border-box;background:transparent;left:${x}px;top:${y}px;width:${width}px;height:${height}px;";})();`;
}

/** Remove the screenshot outline overlay if present. */
export function screenshotOutlineRemoveScript() {
  const id = SCREENSHOT_OUTLINE_OVERLAY_ID;
  return `(function(){var el=document.getElementById(${JSON.stringify(id)});if(el)el.remove();})();`;
}

/** Truncate form field values for describe `typedFields`. */
export function truncateTypedFieldValue(value) {
  const text = value == null ? '' : String(value);
  if (text.length <= TYPED_FIELD_VALUE_MAX_LEN) return text;
  return `${text.slice(0, TYPED_FIELD_VALUE_MAX_LEN)}…`;
}

/**
 * Label for a form control (mirrors in-page collection in describeElement).
 * @param {Record<string, unknown> | null | undefined} el
 */
export function formFieldLabel(el) {
  if (!el || typeof el !== 'object') return '';
  const tag = String(el.tagName ?? '').toLowerCase();
  if (tag !== 'input' && tag !== 'textarea' && tag !== 'select') return '';

  const aria =
    (typeof el.getAttribute === 'function' ? el.getAttribute('aria-label') : null) ||
    el['aria-label'] ||
    '';
  if (typeof aria === 'string' && aria.trim()) return aria.trim();

  const id = el.id;
  if (id && el.ownerDocument?.querySelector) {
    const forLabel = el.ownerDocument.querySelector(`label[for="${String(id).replace(/"/g, '\\"')}"]`);
    const forText = forLabel?.textContent?.trim();
    if (forText) return forText;
  }

  if (typeof el.labels !== 'undefined' && el.labels?.length) {
    const fromLabels = [...el.labels]
      .map((node) => node.textContent?.trim() || '')
      .filter(Boolean)
      .join(' ')
      .trim();
    if (fromLabels) return fromLabels;
  }

  if (typeof el.closest === 'function') {
    const wrap = el.closest('label');
    const wrapText = wrap?.textContent?.trim();
    if (wrapText) return wrapText;
  }

  const name =
    (typeof el.getAttribute === 'function' ? el.getAttribute('name') : null) || el.name || '';
  if (typeof name === 'string' && name.trim()) return name.trim();

  const placeholder =
    (typeof el.getAttribute === 'function' ? el.getAttribute('placeholder') : null) ||
    el.placeholder ||
    '';
  if (typeof placeholder === 'string' && placeholder.trim()) return placeholder.trim();

  return '';
}

/** Stable click-target fingerprint (matches server `ElementFingerprint`). */
export function fingerprintFromDescribe(desc) {
  const d = desc && typeof desc === 'object' ? desc : {};
  return {
    role: String(d.role ?? ''),
    name: String(d.name ?? ''),
    ariaLabel: String(d.ariaLabel ?? d.aria_label ?? ''),
    tag: String(d.tag ?? ''),
    type: String(d.type ?? d.inputType ?? ''),
    isSubmit: Boolean(d.isSubmit),
  };
}

/**
 * Collect typed field rows from form controls (unit-testable; no DOM required).
 * @param {Iterable<Record<string, unknown>>} controls
 */
export function collectTypedFieldsFromControls(controls) {
  const rows = [];
  for (const control of controls) {
    const tag = String(control.tagName ?? '').toLowerCase();
    if (tag === 'input') {
      const type = (
        (typeof control.getAttribute === 'function' ? control.getAttribute('type') : null) ||
        control.type ||
        'text'
      )
        .toString()
        .toLowerCase();
      if (type === 'hidden' || type === 'submit' || type === 'button' || type === 'reset') {
        continue;
      }
    } else if (tag !== 'textarea' && tag !== 'select') {
      continue;
    }

    const label = formFieldLabel(control);
    let value = '';
    if (tag === 'select' && 'value' in control) value = String(control.value ?? '');
    else if ('value' in control) value = String(control.value ?? '');

    if (!label && !value) continue;
    rows.push({
      label,
      value: truncateTypedFieldValue(value),
    });
  }
  return rows;
}

/** Inline JS: label + value for controls in the target element's form. */
const DESCRIBE_TYPED_FIELDS_FN = `function() {
  const el = this;
  if (!el || !el.tagName) return [];
  const form = typeof el.closest === "function" ? el.closest("form") : null;
  if (!form) return [];
  const maxLen = ${TYPED_FIELD_VALUE_MAX_LEN};
  function trunc(v) {
    const s = v == null ? "" : String(v);
    return s.length <= maxLen ? s : s.slice(0, maxLen) + "\\u2026";
  }
  function labelFor(control) {
    const tag = control.tagName.toLowerCase();
    if (tag !== "input" && tag !== "textarea" && tag !== "select") return "";
    const aria = control.getAttribute("aria-label") || "";
    if (aria.trim()) return aria.trim();
    const id = control.id;
    if (id) {
      const forLabel = form.querySelector('label[for="' + id.replace(/"/g, "\\\\\\"") + '"]');
      if (forLabel && forLabel.textContent && forLabel.textContent.trim()) {
        return forLabel.textContent.trim();
      }
    }
  if (control.labels && control.labels.length) {
      const bits = [];
      for (const node of control.labels) {
        const t = node.textContent ? node.textContent.trim() : "";
        if (t) bits.push(t);
      }
      if (bits.length) return bits.join(" ");
    }
    const wrap = typeof control.closest === "function" ? control.closest("label") : null;
    if (wrap && wrap.textContent && wrap.textContent.trim()) return wrap.textContent.trim();
    const name = control.getAttribute("name") || control.name || "";
    if (name.trim()) return name.trim();
    const placeholder = control.getAttribute("placeholder") || "";
    if (placeholder.trim()) return placeholder.trim();
    return "";
  }
  const rows = [];
  const controls = form.querySelectorAll("input, textarea, select");
  for (const control of controls) {
    const tag = control.tagName.toLowerCase();
    if (tag === "input") {
      const type = (control.getAttribute("type") || "text").toLowerCase();
      if (type === "hidden" || type === "submit" || type === "button" || type === "reset") continue;
    }
    const label = labelFor(control);
    let value = "";
    if (tag === "select") value = control.value;
    else if ("value" in control) value = control.value;
    if (!label && !value) continue;
    rows.push({ label: label, value: trunc(value) });
  }
  return rows;
}`;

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
    const mode =
      typeof input?.mode === 'string' && input.mode.trim()
        ? input.mode.trim()
        : 'read only';
    return { agentName, contextLabel, mode };
  }

  function clearTabRefs(tab) {
    if (tab) tab.refMap = new Map();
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

  /**
   * Electron 35's `View` (what `BrowserWindow.contentView` is) lists children
   * on `children` and changes them with `addChildView` / `removeChildView`.
   * `getChildViews` is not on that object, and calling it crashes the main
   * process the first time a page is shown.
   */
  function listedChildViews(parent) {
    if (!parent || !Array.isArray(parent.children)) return [];
    return parent.children;
  }

  function attachView(tab) {
    const win = getWindow?.();
    if (!win || win.isDestroyed()) return;
    const parent = win.contentView;
    if (!parent || typeof parent.addChildView !== 'function') return;
    if (!listedChildViews(parent).includes(tab.view)) {
      parent.addChildView(tab.view);
    }
  }

  function detachView(tab) {
    const win = getWindow?.();
    if (!win || win.isDestroyed()) return;
    const parent = win.contentView;
    if (!parent || typeof parent.removeChildView !== 'function') return;
    if (!listedChildViews(parent).includes(tab.view)) return;
    parent.removeChildView(tab.view);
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
      clearTabRefs(tab);
      syncNavFlags(tab);
      emitState();
      layoutActive();
    });
    wc.on('did-navigate-in-page', (_e, url) => {
      tab.url = url;
      clearTabRefs(tab);
      syncNavFlags(tab);
      emitState();
    });
    wc.on('did-start-loading', () => {
      tab.loading = true;
      tab.error = null;
      clearTabRefs(tab);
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
      refMap: new Map(),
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

  async function withDebugger(tab, work) {
    const wc = tab.view.webContents;
    const dbg = wc.debugger;
    if (!dbg) throw new Error('Debugger is not available on this tab.');
    let attachedHere = false;
    try {
      if (!dbg.isAttached()) {
        dbg.attach('1.3');
        attachedHere = true;
      }
      return await work(dbg, wc);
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

  /** Accessibility / text snapshot via CDP; attach/detach per call. */
  async function accessibilitySnapshot({ tabId = null } = {}) {
    const tab = resolveTab(tabId);
    selectDrivenTab(tab);
    return withDebugger(tab, async (dbg, wc) => {
      const { nodes } = await dbg.sendCommand('Accessibility.getFullAXTree');
      const { text, refs } = buildAxSnapshot(nodes);
      tab.refMap = refs;
      tab.url = wc.getURL() || tab.url;
      return {
        tabId: tab.id,
        url: tab.url,
        title: tabLabel(tab.title, tab.url),
        text,
      };
    });
  }

  /**
   * Describe a snapshot ref: AX fields + DOM tag/type/form/bounds.
   * Live tab URL is always re-read (allowlist re-check on the server).
   */
  async function describeElement({ tabId = null, ref } = {}) {
    if (!ref || typeof ref !== 'string') {
      throw new Error('ref is required');
    }
    const tab = resolveTab(tabId);
    selectDrivenTab(tab);
    const entry = tab.refMap?.get(ref);
    if (!entry) {
      throw new Error(`Unknown or stale ref "${ref}"; take a fresh snapshot.`);
    }
    return withDebugger(tab, async (dbg, wc) => {
      const liveUrl = wc.getURL() || tab.url;
      tab.url = liveUrl;
      let tag = entry.tag || '';
      let inputType = entry.inputType || '';
      let inForm = Boolean(entry.inForm);
      let isSubmit = Boolean(entry.isSubmit);
      let bounds = entry.bounds || null;
      let ariaLabel = entry.ariaLabel || '';
      let typedFields = [];

      if (entry.backendDOMNodeId != null) {
        try {
          const resolved = await dbg.sendCommand('DOM.resolveNode', {
            backendNodeId: entry.backendDOMNodeId,
          });
          const objectId = resolved?.object?.objectId;
          if (objectId) {
            const evaluated = await dbg.sendCommand('Runtime.callFunctionOn', {
              objectId,
              returnByValue: true,
              functionDeclaration: `function() {
                const el = this;
                if (!el || !el.tagName) return null;
                const tagName = el.tagName.toLowerCase();
                const type = (el.getAttribute('type') || '').toLowerCase();
                const aria = el.getAttribute('aria-label') || '';
                const form = typeof el.closest === 'function' ? el.closest('form') : null;
                const submit =
                  type === 'submit' ||
                  el.getAttribute('type') === 'submit' ||
                  (tagName === 'button' && (!type || type === 'submit') && !!form) ||
                  el.getAttribute('aria-label')?.toLowerCase().includes('submit');
                const rect = el.getBoundingClientRect?.();
                return {
                  tag: tagName,
                  type,
                  ariaLabel: aria,
                  inForm: !!form,
                  isSubmit: !!submit,
                  bounds: rect
                    ? { x: rect.x, y: rect.y, width: rect.width, height: rect.height }
                    : null,
                };
              }`,
            });
            const meta = evaluated?.result?.value;
            if (meta) {
              tag = meta.tag || tag;
              inputType = meta.type || inputType;
              ariaLabel = meta.ariaLabel || ariaLabel;
              inForm = Boolean(meta.inForm);
              isSubmit = Boolean(meta.isSubmit);
              bounds = meta.bounds || bounds;
            }

            try {
              const typed = await dbg.sendCommand('Runtime.callFunctionOn', {
                objectId,
                returnByValue: true,
                functionDeclaration: DESCRIBE_TYPED_FIELDS_FN,
              });
              const raw = typed?.result?.value;
              if (Array.isArray(raw)) {
                typedFields = raw
                  .filter((row) => row && typeof row === 'object')
                  .map((row) => ({
                    label: String(row.label ?? ''),
                    value: truncateTypedFieldValue(row.value),
                  }));
              }
            } catch {
              typedFields = [];
            }
          }
        } catch {
          /* keep AX-only metadata when DOM resolve fails */
        }
      }

      return {
        tabId: tab.id,
        url: liveUrl,
        ref,
        role: entry.role || '',
        name: entry.name || '',
        value: entry.value || '',
        ariaLabel,
        tag,
        type: inputType,
        inForm,
        isSubmit,
        bounds,
        typedFields,
      };
    });
  }

  /** Perform click/type/select/press on a snapshot ref via CDP/DOM. */
  async function actOnElement({
    tabId = null,
    action,
    ref,
    text = '',
    key = '',
  } = {}) {
    if (!ref || typeof ref !== 'string') throw new Error('ref is required');
    const allowed = new Set(['click', 'type', 'select', 'press']);
    if (!allowed.has(action)) {
      throw new Error(`unsupported action "${action}"`);
    }
    const tab = resolveTab(tabId);
    selectDrivenTab(tab);
    const entry = tab.refMap?.get(ref);
    if (!entry) {
      throw new Error(`Unknown or stale ref "${ref}"; take a fresh snapshot.`);
    }
    if (entry.backendDOMNodeId == null) {
      throw new Error(`Ref "${ref}" has no DOM node; cannot act.`);
    }

    return withDebugger(tab, async (dbg, wc) => {
      const urlBefore = wc.getURL() || tab.url;
      const resolved = await dbg.sendCommand('DOM.resolveNode', {
        backendNodeId: entry.backendDOMNodeId,
      });
      const objectId = resolved?.object?.objectId;
      if (!objectId) {
        throw new Error(`Ref "${ref}" could not be resolved; take a fresh snapshot.`);
      }

      if (action === 'click') {
        await dbg.sendCommand('Runtime.callFunctionOn', {
          objectId,
          functionDeclaration: `function() {
            this.focus?.();
            this.click?.();
          }`,
        });
      } else if (action === 'type') {
        const value = typeof text === 'string' ? text : '';
        await dbg.sendCommand('Runtime.callFunctionOn', {
          objectId,
          arguments: [{ value }],
          functionDeclaration: `function(value) {
            this.focus?.();
            if ('value' in this) {
              this.value = value;
              this.dispatchEvent(new Event('input', { bubbles: true }));
              this.dispatchEvent(new Event('change', { bubbles: true }));
            } else if (this.isContentEditable) {
              this.textContent = value;
              this.dispatchEvent(new Event('input', { bubbles: true }));
            }
          }`,
        });
      } else if (action === 'select') {
        const value = typeof text === 'string' ? text : '';
        await dbg.sendCommand('Runtime.callFunctionOn', {
          objectId,
          arguments: [{ value }],
          functionDeclaration: `function(value) {
            if (this.tagName && this.tagName.toLowerCase() === 'select') {
              this.value = value;
              this.dispatchEvent(new Event('input', { bubbles: true }));
              this.dispatchEvent(new Event('change', { bubbles: true }));
              return;
            }
            throw new Error('not a select element');
          }`,
        });
      } else if (action === 'press') {
        const keyName = typeof key === 'string' && key.trim() ? key.trim() : 'Enter';
        await dbg.sendCommand('Runtime.callFunctionOn', {
          objectId,
          functionDeclaration: `function() { this.focus?.(); }`,
        });
        await dbg.sendCommand('Input.dispatchKeyEvent', {
          type: 'keyDown',
          key: keyName,
          code: keyName === 'Enter' || keyName === 'Return' ? 'Enter' : keyName,
          windowsVirtualKeyCode: keyName === 'Enter' || keyName === 'Return' ? 13 : 0,
          nativeVirtualKeyCode: keyName === 'Enter' || keyName === 'Return' ? 13 : 0,
          text: keyName === 'Enter' || keyName === 'Return' ? '\r' : '',
        });
        await dbg.sendCommand('Input.dispatchKeyEvent', {
          type: 'keyUp',
          key: keyName,
          code: keyName === 'Enter' || keyName === 'Return' ? 'Enter' : keyName,
          windowsVirtualKeyCode: keyName === 'Enter' || keyName === 'Return' ? 13 : 0,
          nativeVirtualKeyCode: keyName === 'Enter' || keyName === 'Return' ? 13 : 0,
        });
      }

      const urlAfter = wc.getURL() || tab.url;
      tab.url = urlAfter;
      return {
        tabId: tab.id,
        urlBefore,
        urlAfter,
        action,
        ref,
      };
    });
  }

  /** PNG screenshot of an agent-partition tab via capturePage. */
  async function screenshot({ tabId = null, outline = null } = {}) {
    const tab = resolveTab(tabId);
    selectDrivenTab(tab);
    const wc = tab.view.webContents;
    if (typeof wc.capturePage !== 'function') {
      throw new Error('capturePage is not available on this tab.');
    }
    const outlineBounds = normalizeScreenshotOutline(outline);
    let outlined = false;
    if (outlineBounds && typeof wc.executeJavaScript === 'function') {
      try {
        await wc.executeJavaScript(screenshotOutlineInjectScript(outlineBounds), true);
        outlined = true;
      } catch {
        outlined = false;
      }
    }
    try {
      const image = await wc.capturePage();
      const png = image.toPNG();
      return {
        tabId: tab.id,
        url: tab.url,
        title: tabLabel(tab.title, tab.url),
        mimeType: 'image/png',
        data: Buffer.from(png).toString('base64'),
      };
    } finally {
      if (outlined && typeof wc.executeJavaScript === 'function') {
        try {
          await wc.executeJavaScript(screenshotOutlineRemoveScript(), true);
        } catch {
          /* best-effort cleanup */
        }
      }
    }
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

  async function loggedInHosts() {
    return listLoggedInHosts(agentSession());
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
    describeElement,
    actOnElement,
    screenshot,
    goBack,
    goForward,
    reload,
    setBounds,
    show,
    hide,
    getState,
    clearData,
    loggedInHosts,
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
  return buildAxSnapshot(nodes).text;
}

/**
 * Build snapshot text with stable `[ref=eN]` markers and a ref→node map.
 * Map entries keep backendDOMNodeId for describe/act until navigation clears them.
 */
export function buildAxSnapshot(nodes) {
  const refs = new Map();
  if (!Array.isArray(nodes) || nodes.length === 0) {
    return { text: '', refs };
  }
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
  let nextRef = 1;

  function walk(node, depth) {
    if (!node) return;
    const role = axProp(node, 'role') || node.role?.value || 'generic';
    const name = axProp(node, 'name') || node.name?.value || '';
    const value = axProp(node, 'value') || node.value?.value || '';
    const ref = `e${nextRef++}`;
    refs.set(ref, {
      ref,
      role: String(role),
      name: String(name),
      value: String(value),
      ariaLabel: '',
      backendDOMNodeId: node.backendDOMNodeId ?? null,
      tag: '',
      inputType: '',
      inForm: false,
      isSubmit: false,
      bounds: null,
    });
    const bits = [role, `[ref=${ref}]`];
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
  return { text: lines.join('\n'), refs };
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
