import test from 'node:test';
import assert from 'node:assert/strict';
import {
  AGENT_BROWSER_PARTITION,
  createAgentBrowser,
  formatAxTree,
} from '../src/agentBrowser.mjs';
import {
  generateBridgeToken,
  startAgentBrowserBridge,
} from '../src/agentBrowserBridge.mjs';

function fakeWebContents() {
  const listeners = new Map();
  let url = 'about:blank';
  let title = '';
  let destroyed = false;
  let debuggerAttached = false;
  return {
    isDestroyed: () => destroyed,
    getURL: () => url,
    getTitle: () => title,
    canGoBack: () => false,
    canGoForward: () => false,
    loadURL(next) {
      url = next;
      title = next === 'about:blank' ? '' : next;
      listeners.get('did-start-loading')?.(null);
      listeners.get('did-navigate')?.(null, next);
      listeners.get('did-stop-loading')?.();
      return Promise.resolve();
    },
    goBack() {},
    goForward() {},
    reload() {},
    close() {
      destroyed = true;
    },
    on(event, handler) {
      listeners.set(event, handler);
    },
    removeListener(event, handler) {
      if (listeners.get(event) === handler) listeners.delete(event);
    },
    setWindowOpenHandler() {},
    debugger: {
      isAttached: () => debuggerAttached,
      attach() {
        debuggerAttached = true;
      },
      detach() {
        debuggerAttached = false;
      },
      async sendCommand(method) {
        if (method !== 'Accessibility.getFullAXTree') {
          throw new Error(`unexpected CDP ${method}`);
        }
        return {
          nodes: [
            {
              nodeId: '1',
              role: { value: 'RootWebArea' },
              name: { value: 'Example' },
              childIds: ['2'],
            },
            {
              nodeId: '2',
              role: { value: 'heading' },
              name: { value: 'Hello' },
              childIds: [],
            },
          ],
        };
      },
    },
    async capturePage() {
      return {
        toPNG() {
          return Buffer.from('png-bytes');
        },
      };
    },
  };
}

function FakeWebContentsView(options = {}) {
  return {
    partition: options.webPreferences?.partition ?? null,
    webContents: fakeWebContents(),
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
      send() {},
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

function makeBrowser() {
  const defaultSession = { id: 'default' };
  const agentSession = { id: 'agent' };
  return createAgentBrowser({
    WebContentsView: FakeWebContentsView,
    sessionModule: {
      defaultSession,
      fromPartition: () => agentSession,
    },
    getWindow: () => fakeWindow(),
  });
}

async function request(url, { method = 'GET', token, body } = {}) {
  const headers = {};
  if (token) headers.authorization = `Bearer ${token}`;
  if (body !== undefined) {
    headers['content-type'] = 'application/json';
  }
  const res = await fetch(url, {
    method,
    headers,
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const text = await res.text();
  let json;
  try {
    json = JSON.parse(text);
  } catch {
    json = text;
  }
  return { status: res.status, json };
}

test('generateBridgeToken returns a long hex secret', () => {
  const token = generateBridgeToken();
  assert.match(token, /^[0-9a-f]{64}$/);
});

test('formatAxTree flattens role and name', () => {
  const text = formatAxTree([
    { nodeId: '1', role: { value: 'RootWebArea' }, name: { value: 'Page' }, childIds: ['2'] },
    { nodeId: '2', role: { value: 'button' }, name: { value: 'Go' }, childIds: [] },
  ]);
  assert.match(text, /RootWebArea "Page"/);
  assert.match(text, /button "Go"/);
});

test('bridge rejects missing or wrong token', async () => {
  const token = generateBridgeToken();
  const browser = makeBrowser();
  const bridge = startAgentBrowserBridge({ agentBrowser: browser, token });
  const { url } = await bridge.ready;

  const missing = await request(`${url}/tabs`);
  assert.equal(missing.status, 401);

  const wrong = await request(`${url}/tabs`, { token: 'nope' });
  assert.equal(wrong.status, 401);

  await bridge.close();
});

test('bridge listens on 127.0.0.1 only and serves agent-partition tabs', async () => {
  const token = generateBridgeToken();
  const browser = makeBrowser();
  assert.equal(browser.partitionName(), AGENT_BROWSER_PARTITION);
  assert.notEqual(browser.agentSession(), browser.defaultSession());

  const bridge = startAgentBrowserBridge({ agentBrowser: browser, token });
  const { url } = await bridge.ready;
  assert.match(url, /^http:\/\/127\.0\.0\.1:\d+$/);

  const nav = await request(`${url}/navigate`, {
    method: 'POST',
    token,
    body: { url: 'https://example.com' },
  });
  assert.equal(nav.status, 200);
  assert.equal(nav.json.url, 'https://example.com');
  assert.equal(browser.getState().tabs[0].url, 'https://example.com');

  const snap = await request(`${url}/snapshot`, { method: 'POST', token, body: {} });
  assert.equal(snap.status, 200);
  assert.match(snap.json.text, /heading "Hello"/);

  const shot = await request(`${url}/screenshot`, { method: 'POST', token, body: {} });
  assert.equal(shot.status, 200);
  assert.equal(shot.json.mimeType, 'image/png');
  assert.ok(shot.json.data.length > 0);

  const tabs = await request(`${url}/tabs`, { token });
  assert.equal(tabs.status, 200);
  assert.equal(tabs.json.tabs.length, 1);

  // Never expose or mutate the default (app) session via bridge APIs.
  assert.equal(browser.defaultSession().id, 'default');
  assert.equal(browser.agentSession().id, 'agent');

  await bridge.close();
});

test('bridge refuses non-loopback host', () => {
  assert.throws(
    () =>
      startAgentBrowserBridge({
        agentBrowser: makeBrowser(),
        token: 'abc',
        host: '0.0.0.0',
      }),
    /127\.0\.0\.1/,
  );
});

test('navigateAndWait resolves when loadURL finishes synchronously', async () => {
  const browser = makeBrowser();
  const started = Date.now();
  const tab = await browser.navigateAndWait('https://example.com/sync', {
    timeoutMs: 2000,
  });
  assert.equal(tab.url, 'https://example.com/sync');
  assert.ok(Date.now() - started < 1500, 'must not hit the navigate timeout');
});
