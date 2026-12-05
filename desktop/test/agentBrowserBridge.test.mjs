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
  const jsCalls = [];
  return {
    jsCalls,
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
    async executeJavaScript(code, userGesture) {
      jsCalls.push({ code, userGesture });
    },
    debugger: {
      isAttached: () => debuggerAttached,
      attach() {
        debuggerAttached = true;
      },
      detach() {
        debuggerAttached = false;
      },
      async sendCommand(method, params = {}) {
        if (method === 'Accessibility.getFullAXTree') {
          return {
            nodes: [
              {
                nodeId: '1',
                role: { value: 'RootWebArea' },
                name: { value: 'Example' },
                childIds: ['2', '3'],
              },
              {
                nodeId: '2',
                role: { value: 'heading' },
                name: { value: 'Hello' },
                backendDOMNodeId: 10,
                childIds: [],
              },
              {
                nodeId: '3',
                role: { value: 'button' },
                name: { value: 'Preview' },
                backendDOMNodeId: 11,
                childIds: [],
              },
            ],
          };
        }
        if (method === 'DOM.resolveNode') {
          return { object: { objectId: `obj-${params.backendNodeId}` } };
        }
        if (method === 'Runtime.callFunctionOn') {
          const fn = params.functionDeclaration || '';
          if (fn.includes('getBoundingClientRect')) {
            return {
              result: {
                value: {
                  tag: 'button',
                  type: 'button',
                  ariaLabel: '',
                  inForm: false,
                  isSubmit: false,
                  bounds: { x: 10, y: 20, width: 80, height: 32 },
                },
              },
            };
          }
          return { result: { value: null } };
        }
        if (method === 'Input.dispatchKeyEvent') {
          return {};
        }
        throw new Error(`unexpected CDP ${method}`);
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

test('formatAxTree flattens role and name with refs', () => {
  const text = formatAxTree([
    { nodeId: '1', role: { value: 'RootWebArea' }, name: { value: 'Page' }, childIds: ['2'] },
    { nodeId: '2', role: { value: 'button' }, name: { value: 'Go' }, childIds: [] },
  ]);
  assert.match(text, /RootWebArea \[ref=e1\] "Page"/);
  assert.match(text, /button \[ref=e2\] "Go"/);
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
  assert.match(snap.json.text, /heading \[ref=e2\] "Hello"/);
  assert.match(snap.json.text, /button \[ref=e3\] "Preview"/);

  const desc = await request(`${url}/describe`, {
    method: 'POST',
    token,
    body: { ref: 'e3' },
  });
  assert.equal(desc.status, 200);
  assert.equal(desc.json.role, 'button');
  assert.equal(desc.json.name, 'Preview');
  assert.equal(desc.json.tag, 'button');
  assert.equal(desc.json.url, 'https://example.com');
  assert.deepEqual(desc.json.typedFields, []);

  const act = await request(`${url}/act`, {
    method: 'POST',
    token,
    body: { action: 'click', ref: 'e3' },
  });
  assert.equal(act.status, 200);
  assert.equal(act.json.action, 'click');
  assert.equal(act.json.ref, 'e3');
  assert.equal(act.json.urlBefore, 'https://example.com');

  const refusedCommit = await request(`${url}/describe`, {
    method: 'POST',
    token,
    body: { ref: 'missing' },
  });
  assert.equal(refusedCommit.status, 400);
  assert.match(refusedCommit.json.error, /stale ref|Unknown/);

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

test('bridge GET /logged-in-hosts uses the agent session only', async () => {
  const token = generateBridgeToken();
  const cookies = {
    async get() {
      return [{ domain: '.app.example' }, { domain: 'cdn.example' }];
    },
  };
  const browser = createAgentBrowser({
    WebContentsView: FakeWebContentsView,
    sessionModule: {
      defaultSession: { id: 'default', cookies: { async get() { return [{ domain: '.default.example' }]; } } },
      fromPartition: () => ({ id: 'agent', cookies }),
    },
    getWindow: () => fakeWindow(),
  });
  const bridge = startAgentBrowserBridge({ agentBrowser: browser, token });
  const { url } = await bridge.ready;

  const res = await request(`${url}/logged-in-hosts`, { token });
  assert.equal(res.status, 200);
  assert.deepEqual(res.json.hosts, ['app.example', 'cdn.example']);

  await bridge.close();
});

test('bridge POST /screenshot passes outline to agent screenshot', async () => {
  const token = generateBridgeToken();
  let drivenContents = null;
  function TrackingView(options = {}) {
    const view = FakeWebContentsView(options);
    drivenContents = view.webContents;
    return view;
  }
  const browser = createAgentBrowser({
    WebContentsView: TrackingView,
    sessionModule: {
      defaultSession: { id: 'default' },
      fromPartition: () => ({ id: 'agent' }),
    },
    getWindow: () => fakeWindow(),
  });
  const tab = browser.createTab('https://outline.example');
  const bridge = startAgentBrowserBridge({ agentBrowser: browser, token });
  const { url } = await bridge.ready;

  const res = await request(`${url}/screenshot`, {
    method: 'POST',
    token,
    body: { tabId: tab.id, outline: { x: 4, y: 5, width: 60, height: 24 } },
  });
  assert.equal(res.status, 200);
  assert.equal(drivenContents.jsCalls.length, 2);
  assert.match(drivenContents.jsCalls[0].code, /width:60px/);
  assert.match(drivenContents.jsCalls[1].code, /remove\(\)/);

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

test('take over blocks the next bridge call until hand back', async () => {
  const token = generateBridgeToken();
  const browser = makeBrowser();
  const bridge = startAgentBrowserBridge({ agentBrowser: browser, token });
  const { url } = await bridge.ready;

  const first = await request(`${url}/navigate`, {
    method: 'POST',
    token,
    body: {
      url: 'https://example.com/one',
      holder: { agentName: 'Researcher', contextLabel: 'ticket "Weekly"' },
    },
  });
  assert.equal(first.status, 200);
  assert.equal(browser.getState().holder?.agentName, 'Researcher');
  assert.equal(browser.getState().paused, false);

  browser.takeOver();
  assert.equal(browser.getState().paused, true);

  let secondResolved = false;
  const secondPromise = request(`${url}/snapshot`, {
    method: 'POST',
    token,
    body: { holder: { agentName: 'Researcher', contextLabel: 'ticket "Weekly"' } },
  }).then((res) => {
    secondResolved = true;
    return res;
  });

  await new Promise((r) => setTimeout(r, 80));
  assert.equal(secondResolved, false, 'paused call must wait');

  browser.handBack();
  const second = await secondPromise;
  assert.equal(second.status, 200);
  assert.match(second.json.text, /heading \[ref=e\d+\] "Hello"/);
  assert.equal(browser.getState().paused, false);

  await bridge.close();
});

test('paused bridge call times out with paused by user', async () => {
  const token = generateBridgeToken();
  const browser = makeBrowser();
  const bridge = startAgentBrowserBridge({
    agentBrowser: browser,
    token,
    pauseWaitMs: 80,
  });
  const { url } = await bridge.ready;

  browser.takeOver();
  const started = Date.now();
  const res = await request(`${url}/tabs`, {
    method: 'POST',
    token,
    body: { holder: { agentName: 'Researcher', contextLabel: 'chat' } },
  });
  assert.equal(res.status, 400);
  assert.match(String(res.json.error), /paused by user/);
  assert.ok(Date.now() - started >= 70);

  await bridge.close();
});

test('bridge-driven snapshot selects the driven tab for the live view', async () => {
  const token = generateBridgeToken();
  const browser = makeBrowser();
  const a = browser.createTab('https://a.example', { select: true });
  const b = browser.createTab('https://b.example', { select: false });
  assert.equal(browser.getState().activeTabId, a.id);

  const bridge = startAgentBrowserBridge({ agentBrowser: browser, token });
  const { url } = await bridge.ready;

  const snap = await request(`${url}/snapshot`, {
    method: 'POST',
    token,
    body: { tabId: b.id },
  });
  assert.equal(snap.status, 200);
  assert.equal(browser.getState().activeTabId, b.id);

  await bridge.close();
});
