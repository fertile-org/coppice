/**
 * Loopback HTTP bridge: server MCP tools drive agent-partition tabs only.
 * Listens on 127.0.0.1; requires Authorization: Bearer <token>.
 */
import { randomBytes } from 'node:crypto';
import http from 'node:http';

export function generateBridgeToken() {
  return randomBytes(32).toString('hex');
}

function readJson(req) {
  return new Promise((resolve, reject) => {
    const chunks = [];
    let size = 0;
    req.on('data', (chunk) => {
      size += chunk.length;
      if (size > 1_000_000) {
        reject(new Error('Request body too large'));
        req.destroy();
        return;
      }
      chunks.push(chunk);
    });
    req.on('end', () => {
      if (chunks.length === 0) {
        resolve({});
        return;
      }
      try {
        resolve(JSON.parse(Buffer.concat(chunks).toString('utf8')));
      } catch (err) {
        reject(new Error(`Invalid JSON: ${err.message}`));
      }
    });
    req.on('error', reject);
  });
}

function sendJson(res, status, body) {
  const payload = JSON.stringify(body);
  res.writeHead(status, {
    'Content-Type': 'application/json; charset=utf-8',
    'Content-Length': Buffer.byteLength(payload),
  });
  res.end(payload);
}

function unauthorized(res) {
  sendJson(res, 401, { error: 'unauthorized' });
}

/**
 * @param {object} options
 * @param {ReturnType<import('./agentBrowser.mjs').createAgentBrowser>} options.agentBrowser
 * @param {string} options.token
 * @param {string} [options.host]
 */
export function startAgentBrowserBridge({ agentBrowser, token, host = '127.0.0.1' }) {
  if (!agentBrowser) throw new Error('agentBrowser is required');
  if (!token || typeof token !== 'string') throw new Error('token is required');
  if (host !== '127.0.0.1') throw new Error('bridge must bind to 127.0.0.1');

  const server = http.createServer(async (req, res) => {
    const auth = req.headers.authorization ?? '';
    if (auth !== `Bearer ${token}`) {
      unauthorized(res);
      return;
    }

    try {
      const url = new URL(req.url ?? '/', 'http://127.0.0.1');
      const path = url.pathname;
      const method = req.method ?? 'GET';

      if (method === 'GET' && path === '/tabs') {
        sendJson(res, 200, agentBrowser.getState());
        return;
      }

      if (method === 'POST' && path === '/navigate') {
        const body = await readJson(req);
        const result = await agentBrowser.navigateAndWait(body.url, {
          tabId: body.tabId ?? null,
          timeoutMs: Number(body.timeoutMs) > 0 ? Number(body.timeoutMs) : 30000,
        });
        sendJson(res, 200, result);
        return;
      }

      if (method === 'POST' && path === '/snapshot') {
        const body = await readJson(req);
        const result = await agentBrowser.accessibilitySnapshot({
          tabId: body.tabId ?? null,
        });
        sendJson(res, 200, result);
        return;
      }

      if (method === 'POST' && path === '/screenshot') {
        const body = await readJson(req);
        const result = await agentBrowser.screenshot({
          tabId: body.tabId ?? null,
        });
        sendJson(res, 200, result);
        return;
      }

      if (method === 'POST' && path === '/list_tabs') {
        sendJson(res, 200, agentBrowser.getState());
        return;
      }

      sendJson(res, 404, { error: 'not found' });
    } catch (err) {
      sendJson(res, 400, { error: err?.message || String(err) });
    }
  });

  let closed = false;

  const ready = new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, host, () => {
      const addr = server.address();
      if (!addr || typeof addr === 'string') {
        reject(new Error('bridge failed to bind'));
        return;
      }
      resolve({
        url: `http://127.0.0.1:${addr.port}`,
        port: addr.port,
      });
    });
  });

  return {
    ready,
    close() {
      if (closed) return Promise.resolve();
      closed = true;
      return new Promise((resolve) => {
        server.close(() => resolve());
      });
    },
  };
}
