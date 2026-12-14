#!/usr/bin/env node
/**
 * QA evidence stills for the homepage and the review-ui blog note.
 *
 * Same stack as `make screenshot` (desktop mode). Seeds one awesome-app ticket
 * in Wait for Human Review, with an approved plan, a real commit, and
 * screenshots under the ticket's qa-evidence folder.
 *
 *   COPPICE_SCREENSHOT_LOCAL=1 node e2e/screenshot/capture-qa.mjs
 *
 * Writes:
 *   website/public/home/qa.png                         1440×800
 *   website/public/blog/review-ui-changes/panel.png   1440×900
 *   website/public/blog/review-ui-changes/screen.png  the opened screenshot
 */

import { mkdir, mkdtemp, readFile, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { spawn } from 'node:child_process';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';
import { composeInvocation } from './compose-cli.mjs';
import { resetMarketingWorkspace } from './seed.mjs';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(HERE, '../..');
const API = process.env.COPPICE_API_URL ?? 'http://127.0.0.1:5000';
const WEB = process.env.COPPICE_WEB_URL ?? 'http://127.0.0.1:5001';
const LOCAL = process.env.COPPICE_SCREENSHOT_LOCAL === '1';
const PROJECT = process.env.COPPICE_COMPOSE_PROJECT ?? 'coppice-screenshot';
const REPO_NAME = 'awesome-app';
const REPO_PATH = '/tmp/coppice-screenshot-repo';
const TICKET_TITLE = 'Add a dark mode toggle to Settings';
const VIEWPORT = { width: 1440, height: 900 };

const PLAN = `## Plan

### Approach
Add a dark mode switch on the Settings page, and keep the choice on this machine.

### Steps
- [ ] Add the Settings toggle
- [ ] Keep the choice on this machine

### Acceptance criteria
- [ ] Settings shows a dark mode switch
- [ ] The choice stays on after a reload
- [ ] The page follows that choice
`;

const RESULTS = [
  {
    criterion: 'Settings shows a dark mode switch',
    status: 'met',
    evidence: 'Opened Settings. The Dark mode row has a switch.',
    screenshots: ['c0-s0.png'],
    steps: ['Settings, with the switch off'],
  },
  {
    criterion: 'The choice stays on after a reload',
    status: 'met',
    evidence: 'Turned the switch on, reloaded, and it stayed on.',
    screenshots: ['c1-s0.png'],
    steps: ['The switch still on after a reload'],
  },
  {
    criterion: 'The page follows that choice',
    status: 'met',
    evidence: 'With the switch on, the page uses the dark background.',
    screenshots: ['c2-s0.png'],
    steps: ['The page in the dark theme'],
  },
];

function fail(message) {
  console.error(`qa: ${message}`);
  process.exit(1);
}

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function run(command, args, { input, env, cwd = REPO_ROOT } = {}) {
  return new Promise((resolve, reject) => {
    const child = spawn(command, args, {
      cwd,
      env: env ? { ...process.env, ...env } : process.env,
      stdio: ['pipe', 'pipe', 'pipe'],
    });
    let stdout = '';
    let stderr = '';
    child.stdout.on('data', (chunk) => {
      stdout += chunk;
    });
    child.stderr.on('data', (chunk) => {
      stderr += chunk;
    });
    child.on('error', reject);
    child.stdin.on('error', () => {});
    child.on('close', (code) => {
      if (code !== 0) {
        reject(new Error(`${command} ${args.join(' ')} failed (${code}): ${stderr || stdout}`));
        return;
      }
      resolve(stdout);
    });
    if (input !== undefined) child.stdin.end(input);
    else child.stdin.end();
  });
}

function composeArgs(extra) {
  const invocation = composeInvocation(extra, { project: PROJECT });
  return [invocation.bin, invocation.args];
}

function sqlQuote(value) {
  return `'${String(value).replaceAll("'", "''")}'`;
}

async function psql(sql, { tuples = false } = {}) {
  const flags = ['-v', 'ON_ERROR_STOP=1'];
  if (tuples) flags.push('-t', '-A');
  else flags.push('-q');
  if (LOCAL) {
    return run(
      'psql',
      [
        '-h',
        '127.0.0.1',
        '-p',
        process.env.PGPORT || '5433',
        '-U',
        'coppice',
        '-d',
        'coppice',
        ...flags,
      ],
      { input: sql, env: { PGPASSWORD: process.env.PGPASSWORD || 'coppice' } },
    );
  }
  const [bin, args] = composeArgs([
    'exec',
    '-T',
    'postgres',
    'psql',
    '-U',
    'coppice',
    '-d',
    'coppice',
    ...flags,
  ]);
  return run(bin, args, { input: sql });
}

async function api(method, apiPath, auth, body) {
  const headers = { cookie: auth.cookie };
  if (body !== undefined) headers['content-type'] = 'application/json';
  if (method !== 'GET') headers['x-csrf-token'] = auth.csrfToken;
  const res = await fetch(`${API}${apiPath}`, {
    method,
    headers,
    body: body !== undefined ? JSON.stringify(body) : undefined,
  });
  if (!res.ok) fail(`${method} ${apiPath} failed: ${res.status} ${await res.text()}`);
  if (res.status === 204) return null;
  const text = await res.text();
  return text ? JSON.parse(text) : null;
}

async function desktopSession() {
  const res = await fetch(`${API}/api/auth/desktop-session`, { method: 'POST' });
  if (!res.ok) fail(`desktop-session failed: ${res.status} ${await res.text()}`);
  const setCookie =
    typeof res.headers.getSetCookie === 'function'
      ? res.headers.getSetCookie()
      : [res.headers.get('set-cookie')].filter(Boolean);
  const match = setCookie.map((header) => /coppice_session=([^;]+)/.exec(header)).find(Boolean);
  if (!match) fail('desktop-session did not return coppice_session');
  const body = await res.json();
  if (!body.csrfToken) fail('desktop-session did not return csrfToken');
  return { cookie: `coppice_session=${match[1]}`, csrfToken: body.csrfToken };
}

async function heroGit(mode, short) {
  const script = await readFile(path.join(HERE, 'seed-hero-repo.sh'), 'utf8');
  const args = ['-s', '--', mode];
  if (short) args.push(short);
  let stdout;
  if (LOCAL) {
    stdout = await run('sh', args, { input: script });
  } else {
    const uid = process.env.COPPICE_UID ?? String(process.getuid?.() ?? 1000);
    const gid = process.env.COPPICE_GID ?? String(process.getgid?.() ?? 1000);
    const [bin, compose] = composeArgs(['exec', '-T', '-u', `${uid}:${gid}`, 'server', 'sh', '-s', '--', mode]);
    if (short) compose.push(short);
    stdout = await run(bin, compose, { input: script });
  }
  return stdout
    .trim()
    .split('\n')
    .map((line) => line.trim())
    .filter(Boolean)
    .at(-1);
}

function settingsHtml({ on, dark }) {
  const page = dark ? '#1c1917' : '#f6f1e9';
  const card = dark ? '#292524' : '#fffdf8';
  const ink = dark ? '#faf7f2' : '#1c1917';
  const muted = dark ? '#a8a29e' : '#6b645b';
  const track = on ? '#2f6b4f' : dark ? '#44403c' : '#d6d3d1';
  const knob = on ? 'right:3px' : 'left:3px';
  return `<!doctype html>
<html>
<body style="margin:0;background:${page};color:${ink};font-family:Georgia,serif">
  <div style="padding:36px 40px">
    <h1 style="margin:0 0 6px;font-size:28px">Settings</h1>
    <p style="margin:0 0 22px;color:${muted};font-family:system-ui,sans-serif;font-size:14px">Preferences for awesome-app on this machine.</p>
    <div style="background:${card};border-radius:12px;padding:16px 18px;display:flex;justify-content:space-between;align-items:center;gap:24px">
      <div>
        <div style="font-family:system-ui,sans-serif;font-weight:650">Dark mode</div>
        <div style="color:${muted};font-family:system-ui,sans-serif;font-size:13px;margin-top:2px">Use the dark theme on this machine.</div>
      </div>
      <div style="width:44px;height:26px;border-radius:999px;background:${track};position:relative;flex:none">
        <div style="width:20px;height:20px;border-radius:50%;background:#fff;position:absolute;top:3px;${knob}"></div>
      </div>
    </div>
  </div>
</body>
</html>`;
}

async function writeThumbs(dir) {
  const browser = await chromium.launch({ headless: true, args: ['--disable-dev-shm-usage'] });
  try {
    const page = await browser.newPage({ viewport: { width: 640, height: 360 }, deviceScaleFactor: 1 });
    const shots = [
      ['c0-s0.png', { on: false, dark: false }],
      ['c1-s0.png', { on: true, dark: false }],
      ['c2-s0.png', { on: true, dark: true }],
    ];
    for (const [name, look] of shots) {
      await page.setContent(settingsHtml(look));
      await page.screenshot({ path: path.join(dir, name), type: 'png' });
    }
  } finally {
    await browser.close();
  }
}

async function launchBrowser() {
  try {
    return await chromium.launch({ headless: true, args: ['--disable-dev-shm-usage'] });
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    console.log(`qa: bundled Chromium failed (${message.split('\n')[0]}). Trying Google Chrome.`);
    return chromium.launch({ channel: 'chrome', headless: true, args: ['--disable-dev-shm-usage'] });
  }
}

async function ffmpeg(args) {
  await run('ffmpeg', args);
}

async function main() {
  for (let attempt = 1; attempt <= 30; attempt += 1) {
    try {
      const health = await fetch(`${API}/health`);
      const web = await fetch(WEB);
      if (health.ok && web.ok) break;
    } catch {
      // not ready yet
    }
    if (attempt === 30) fail(`API or web is not ready (${API}, ${WEB})`);
    await sleep(1000);
  }
  const caps = await fetch(`${API}/api/auth/capabilities`);
  if (!caps.ok) fail(`capabilities failed: ${caps.status}`);
  const capabilities = await caps.json();
  if (capabilities.desktopMode !== true) fail('server is not in desktop_mode');

  const auth = await desktopSession();
  await resetMarketingWorkspace();
  await heroGit('init');
  const repo = await api('POST', '/api/repos', auth, {
    name: REPO_NAME,
    localPath: REPO_PATH,
    defaultBranch: 'main',
  });
  if (repo.verificationStatus !== 'ready') {
    fail(`repo is not ready: ${repo.verificationStatus} ${repo.verificationError ?? ''}`);
  }
  const existing = await api('GET', '/api/agents', auth);
  const qcAgent = (existing.items ?? []).find((agent) => agent.presetSource === 'qc');
  if (!qcAgent) fail('qc roster agent is missing');
  const agent = await api('PATCH', `/api/agents/${qcAgent.id}`, auth, {
    name: 'QA',
    enabled: true,
  });
  const board = await api('POST', '/api/boards', auth, { name: REPO_NAME });
  const ticket = await api('POST', `/api/boards/${board.id}/tickets`, auth, {
    title: TICKET_TITLE,
    description: 'Settings should offer a dark mode switch and keep that choice on this machine.',
    priority: 'high',
  });
  await api('PATCH', `/api/tickets/${ticket.id}`, auth, {
    skipPlanning: true,
    repoId: repo.id,
    priority: 'high',
  });
  await api('POST', `/api/tickets/${ticket.id}/assign`, auth, { agentId: agent.id });
  await api('PATCH', `/api/tickets/${ticket.id}/status`, auth, { status: 'wait_for_final_review' });

  const short = ticket.id.split('-')[0];
  const worktree = await heroGit('worktree', short);
  if (!worktree?.startsWith('/data/worktrees/')) fail(`worktree path missing: ${worktree}`);
  const uid = process.env.COPPICE_UID ?? String(process.getuid?.() ?? 1000);
  const gid = process.env.COPPICE_GID ?? String(process.getgid?.() ?? 1000);
  const [gitBin, gitArgs] = composeArgs([
    'exec',
    '-T',
    '-u',
    `${uid}:${gid}`,
    'server',
    'git',
    '-C',
    worktree,
    'rev-parse',
    'HEAD',
  ]);
  const sha = (await run(gitBin, gitArgs)).trim();
  if (!/^[0-9a-f]{40}$/.test(sha)) fail(`worktree HEAD is not a sha: ${sha}`);

  const version = (
    await psql(`SELECT content_version FROM tickets WHERE id = ${sqlQuote(ticket.id)};`, { tuples: true })
  ).trim();
  const planId = (await psql('SELECT gen_random_uuid()::text;', { tuples: true })).trim();
  await psql(`
    INSERT INTO ticket_plans (id, ticket_id, revision, body, content_version)
    VALUES (${sqlQuote(planId)}, ${sqlQuote(ticket.id)}, 1, ${sqlQuote(PLAN)}, ${Number(version)});
    UPDATE tickets
    SET approved_plan_id = ${sqlQuote(planId)},
        approved_plan_content_version = ${Number(version)},
        branch_name = ${sqlQuote(`agent/${short}-theme-toggle`)}
    WHERE id = ${sqlQuote(ticket.id)};
    INSERT INTO ticket_criteria_results (ticket_id, commit_sha, results)
    VALUES (${sqlQuote(ticket.id)}, ${sqlQuote(sha)}, ${sqlQuote(JSON.stringify(RESULTS))}::jsonb);
  `);

  const evidenceDir = `/data/artifacts/tickets/${ticket.id}/qa-evidence`;
  const localEvidence = await mkdtemp(path.join(tmpdir(), 'coppice-qa-'));
  await writeThumbs(localEvidence);
  const [mkdirBin, mkdirArgs] = composeArgs(['exec', '-T', '-u', '0:0', 'server', 'mkdir', '-p', evidenceDir]);
  await run(mkdirBin, mkdirArgs);
  const [cpBin, cpArgs] = composeArgs(['cp', `${localEvidence}/.`, `server:${evidenceDir}`]);
  await run(cpBin, cpArgs);

  const browser = await launchBrowser();
  try {
    const page = await browser.newPage({
      viewport: VIEWPORT,
      deviceScaleFactor: 1,
      colorScheme: 'dark',
      locale: 'en-US',
    });
    await page.addInitScript(() => {
      localStorage.setItem('coppice.theme', 'dark');
      localStorage.setItem('coppice.sidebar.collapsed', '1');
      localStorage.setItem('coppice.plugins.guideOpen', '0');
    });
    await page.goto(`${WEB}/boards/${board.id}?ticket=${ticket.id}`, { waitUntil: 'domcontentloaded' });
    await page.getByRole('heading', { name: TICKET_TITLE }).first().waitFor({ timeout: 30_000 });
    await page.getByText('QA evidence').waitFor({ timeout: 15_000 });
    await page.getByText('3/3 met').waitFor();
    await page.getByTestId('qa-evidence-card').getByText('Settings shows a dark mode switch').waitFor();
    const framed = await page.evaluate(() => {
      for (const el of document.querySelectorAll('dd')) {
        if ((el.textContent || '').includes('/data/') && el.parentElement) {
          el.parentElement.style.display = 'none';
        }
      }
      const card = document.querySelector('[data-testid="qa-evidence-card"]');
      const heading = card?.querySelector('h3') ?? null;
      const tabs = document.querySelector('[aria-label="Ticket sections"]');
      if (!heading || !tabs) return null;
      const anchor = tabs.getBoundingClientRect().bottom + 12;
      for (let pass = 0; pass < 4; pass += 1) {
        const delta = heading.getBoundingClientRect().top - anchor;
        if (Math.abs(delta) < 2) break;
        let node = heading.parentElement;
        let moved = false;
        while (node) {
          const style = getComputedStyle(node);
          const canScroll =
            /(auto|scroll)/.test(style.overflowY) && node.scrollHeight > node.clientHeight + 4;
          if (canScroll) {
            const before = node.scrollTop;
            node.scrollTop += delta;
            if (Math.abs(node.scrollTop - before) > 1) {
              moved = true;
              break;
            }
          }
          node = node.parentElement;
        }
        if (!moved) break;
      }
      const header = document.querySelector('[aria-label="Ticket detail"] header');
      const last = [...(card?.querySelectorAll('p') ?? [])].find((node) =>
        (node.textContent || '').includes('The page follows that choice'),
      );
      return {
        headingTop: Math.round(heading.getBoundingClientRect().top),
        tabsBottom: Math.round(tabs.getBoundingClientRect().bottom),
        headerTop: header ? Math.round(header.getBoundingClientRect().top) : null,
        lastBottom: last ? Math.round(last.getBoundingClientRect().bottom) : null,
      };
    });
    if (!framed) fail('QA evidence heading was not found');
    if (framed.headerTop == null || framed.headerTop < 0) fail(`header is out of frame: ${JSON.stringify(framed)}`);
    if (framed.headingTop < framed.tabsBottom || framed.headingTop > framed.tabsBottom + 40) {
      fail(`QA evidence is not under the tabs: ${JSON.stringify(framed)}`);
    }
    if (framed.lastBottom == null || framed.lastBottom > 860) {
      fail(`last criterion is out of frame: ${JSON.stringify(framed)}`);
    }

    const blogDir = path.join(REPO_ROOT, 'website/public/blog/review-ui-changes');
    const homeDir = path.join(REPO_ROOT, 'website/public/home');
    await mkdir(blogDir, { recursive: true });
    await mkdir(homeDir, { recursive: true });
    const panel = path.join(blogDir, 'panel.png');
    await page.screenshot({ path: panel, type: 'png', animations: 'disabled' });
    await ffmpeg([
      '-y',
      '-i',
      panel,
      '-vf',
      'crop=1440:800:0:0',
      path.join(homeDir, 'qa.png'),
    ]);

    await page.getByRole('button', { name: 'Screenshot: c0-s0.png' }).click();
    const dialog = page.getByRole('dialog');
    await dialog.waitFor();
    await dialog.getByText('Settings, with the switch off').waitFor();
    await page.screenshot({ path: path.join(blogDir, 'screen.png'), type: 'png', animations: 'disabled' });
    console.log('qa: wrote home/qa.png and blog/review-ui-changes/{panel,screen}.png');
    console.log(`qa: frame ${JSON.stringify(framed)}`);
  } finally {
    await browser.close();
  }
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
