import test from 'node:test';
import assert from 'node:assert/strict';
import {
  AGENT_BROWSER_PARTITION,
  agentWindowOpenAction,
  clearAgentBrowserData,
  createAgentBrowser,
  isAllowedAgentUrl,
  normalizeAgentUrl,
  parseClearOrigin,
} from '../src/agentBrowser.mjs';

test('agent partition is persistent and named for Coppice agents', () => {
  assert.equal(AGENT_BROWSER_PARTITION, 'persist:coppice-agent');
  assert.equal(AGENT_BROWSER_PARTITION.startsWith('persist:'), true);
});

test('normalizeAgentUrl accepts http(s) and bare hosts', () => {
  assert.equal(normalizeAgentUrl('https://x.com/home'), 'https://x.com/home');
  assert.equal(normalizeAgentUrl('x.com'), 'https://x.com');
  assert.equal(normalizeAgentUrl(''), 'about:blank');
  assert.equal(normalizeAgentUrl('about:blank'), 'about:blank');
  assert.equal(normalizeAgentUrl('file:///etc/passwd'), null);
  assert.equal(normalizeAgentUrl('javascript:alert(1)'), null);
});

test('isAllowedAgentUrl and window-open policy keep file/js out', () => {
  assert.equal(isAllowedAgentUrl('https://substack.com'), true);
  assert.equal(isAllowedAgentUrl('file:///tmp'), false);
  assert.equal(agentWindowOpenAction('https://x.com'), 'new-tab');
  assert.equal(agentWindowOpenAction('javascript:void(0)'), 'deny');
});

test('parseClearOrigin requires a real site', () => {
  assert.equal(parseClearOrigin('https://x.com/path'), 'https://x.com');
  assert.equal(parseClearOrigin('x.com'), 'https://x.com');
  assert.equal(parseClearOrigin(''), null);
  assert.equal(parseClearOrigin('about:blank'), null);
});

test('clearAgentBrowserData clears one origin or all on the given session only', async () => {
  const calls = [];
  const ses = {
    async clearData(options) {
      calls.push({ method: 'clearData', options });
    },
    async clearStorageData() {
      throw new Error('clearStorageData should not run when clearData exists');
    },
  };

  await clearAgentBrowserData(ses, { origin: 'https://x.com/login' });
  assert.deepEqual(calls, [{ method: 'clearData', options: { origins: ['https://x.com'] } }]);

  calls.length = 0;
  await clearAgentBrowserData(ses, {});
  assert.deepEqual(calls, [{ method: 'clearData', options: undefined }]);

  await assert.rejects(
    () => clearAgentBrowserData(ses, { origin: 'file:///tmp' }),
    /valid http\(s\)/,
  );
});

test('clearAgentBrowserData falls back to clearStorageData', async () => {
  const calls = [];
  const ses = {
    async clearStorageData(options) {
      calls.push(options);
    },
  };
  await clearAgentBrowserData(ses, { origin: 'https://example.com' });
  assert.equal(calls.length, 1);
  assert.equal(calls[0].origin, 'https://example.com');
  assert.ok(calls[0].storages.includes('cookies'));
});

function fakeWebContents() {
  const listeners = new Map();
  let url = 'about:blank';
  let title = '';
  let destroyed = false;
  return {
    isDestroyed: () => destroyed,
    getURL: () => url,
    getTitle: () => title,
    canGoBack: () => false,
    canGoForward: () => false,
    loadURL(next) {
      url = next;
      title = next === 'about:blank' ? '' : next;
      listeners.get('did-navigate')?.(null, next);
      listeners.get('did-stop-loading')?.();
      return Promise.resolve();
    },
    goBack() {},
    goForward() {},
    reload() {
      listeners.get('did-start-loading')?.();
      listeners.get('did-stop-loading')?.();
    },
    close() {
      destroyed = true;
    },
    on(event, handler) {
      listeners.set(event, handler);
    },
    setWindowOpenHandler() {},
    emitFail(description, validatedURL = url) {
      listeners.get('did-fail-load')?.(null, -105, description, validatedURL, true);
    },
  };
}

function FakeWebContentsView(options = {}) {
  const webContents = fakeWebContents();
  return {
    partition: options.webPreferences?.partition ?? null,
    webContents,
    bounds: null,
    visible: true,
    setBounds(bounds) {
      this.bounds = bounds;
    },
    setVisible(value) {
      this.visible = value;
    },
  };
}

function fakeWindow() {
  const children = [];
  return {
    isDestroyed: () => false,
    webContents: {
      isDestroyed: () => false,
      sends: [],
      send(channel, payload) {
        this.sends.push({ channel, payload });
      },
    },
    contentView: {
      addChildView(view) {
        if (!children.includes(view)) children.push(view);
      },
      removeChildView(view) {
        const index = children.indexOf(view);
        if (index >= 0) children.splice(index, 1);
      },
      getChildViews: () => [...children],
    },
  };
}

test('createAgentBrowser uses the agent partition, not the default session', async () => {
  const partitions = [];
  const defaultCookies = new Map();
  const agentCookies = new Map();

  const sessionModule = {
    defaultSession: {
      cookies: {
        async get() {
          return [...defaultCookies.values()];
        },
        async set(details) {
          defaultCookies.set(`${details.name}|${details.url}`, details);
        },
      },
    },
    fromPartition(partition) {
      partitions.push(partition);
      return {
        cookies: {
          async get() {
            return [...agentCookies.values()];
          },
          async set(details) {
            agentCookies.set(`${details.name}|${details.url}`, details);
          },
        },
        async clearData(options) {
          if (options?.origins) {
            for (const key of [...agentCookies.keys()]) {
              if (options.origins.some((origin) => key.includes(origin))) {
                agentCookies.delete(key);
              }
            }
            return;
          }
          agentCookies.clear();
        },
      };
    },
  };

  const win = fakeWindow();
  const browser = createAgentBrowser({
    WebContentsView: FakeWebContentsView,
    sessionModule,
    getWindow: () => win,
  });

  assert.equal(browser.partitionName(), AGENT_BROWSER_PARTITION);
  assert.notEqual(browser.agentSession(), browser.defaultSession());

  await browser.agentSession().cookies.set({
    url: 'https://x.com',
    name: 'auth',
    value: 'agent-secret',
  });
  await browser.defaultSession().cookies.set({
    url: 'https://x.com',
    name: 'app',
    value: 'app-cookie',
  });

  const fromDefault = await browser.defaultSession().cookies.get();
  const fromAgent = await browser.agentSession().cookies.get();
  assert.equal(fromDefault.some((c) => c.name === 'auth'), false);
  assert.equal(fromAgent.some((c) => c.name === 'app'), false);
  assert.equal(fromAgent.some((c) => c.name === 'auth'), true);

  const created = browser.createTab('https://x.com');
  const view = win.contentView.getChildViews()[0];
  assert.equal(view.partition, AGENT_BROWSER_PARTITION);
  assert.equal(created.url, 'https://x.com');
  assert.ok(partitions.includes(AGENT_BROWSER_PARTITION) || view.partition === AGENT_BROWSER_PARTITION);

  await browser.clearData({ origin: 'https://x.com' });
  assert.equal((await browser.agentSession().cookies.get()).length, 0);
  assert.equal((await browser.defaultSession().cookies.get()).length, 1);

  await browser.clearData();
  assert.equal((await browser.defaultSession().cookies.get()).length, 1);
});

test('createAgentBrowser tracks tabs and hides the view for about:blank', () => {
  const win = fakeWindow();
  const browser = createAgentBrowser({
    WebContentsView: FakeWebContentsView,
    sessionModule: {
      defaultSession: {},
      fromPartition: () => ({ async clearData() {} }),
    },
    getWindow: () => win,
  });

  browser.show();
  browser.setBounds({ x: 10, y: 20, width: 800, height: 600 });
  const tab = browser.createTab('about:blank');
  assert.equal(tab.url, 'about:blank');
  const view = win.contentView.getChildViews()[0];
  assert.equal(view.visible, false);

  browser.navigate(tab.id, 'https://example.com');
  assert.equal(view.visible, true);
  assert.deepEqual(view.bounds, { x: 10, y: 20, width: 800, height: 600 });

  browser.hide();
  assert.equal(view.visible, false);
  assert.equal(win.contentView.getChildViews().length, 0);
});
