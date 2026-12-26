#!/usr/bin/env node
/**
 * Dark-theme docs screenshots and looping clips.
 *
 * Renders the real web/src UI with fixture data, crops each still around the
 * panel being explained, and writes WebP/MP4/WebM files into
 * website/public/assets/docs/. Intermediate PNGs stay in a temp directory.
 *
 *   npm run docs-media
 */

import { spawnSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const repo = path.resolve(here, '../..');
const web = path.join(repo, 'web');
const docsDir = path.join(repo, 'website/public/assets/docs');
const heroDir = path.join(here, 'src/hero');
const scratch = mkdtempSync(path.join(tmpdir(), 'coppice-docs-media-'));

const STILLS = [
  { id: 'DocsNewAgent', file: 'new-agent', crop: '980:884:230:8' },
  { id: 'DocsBacklogTicket', file: 'backlog-ticket', crop: '700:884:224:8' },
  { id: 'DocsModelPicker', file: 'model-picker', crop: '980:884:230:8' },
  { id: 'DocsPluginMarketplace', file: 'plugin-marketplace', crop: '1216:820:224:0' },
  { id: 'DocsSignInCard', file: 'sign-in-card', crop: '960:860:480:20' },
  { id: 'DocsBrowserSignIn', file: 'browser-sign-in', crop: '1192:828:224:48' },
  { id: 'DocsPlanReview', file: 'plan-review', crop: '1296:900:144:0' },
  { id: 'DocsDesignOptions', file: 'design-options', crop: '1408:868:16:16' },
  { id: 'DocsDiffReview', file: 'diff-review', crop: '1416:888:12:8' },
  { id: 'DocsQaEvidence', file: 'qa-evidence', crop: '1296:900:144:0' },
  { id: 'DocsTicketCard', file: 'ticket-card', crop: '1296:900:144:0' },
  { id: 'DocsKnowledgeBase', file: 'knowledge-base', crop: '1216:900:224:0' },
];

const VIDEOS = [
  { id: 'DocsBoardWorkflow', file: 'board-workflow', crop: null, posterFrame: 8 },
  { id: 'DocsPlanAndDesign', file: 'plan-and-design', crop: '1408:900:16:0', posterFrame: 134 },
  { id: 'DocsDiffAndAccept', file: 'diff-and-accept', crop: '1408:900:16:0', posterFrame: 136 },
];

function run(bin, args, cwd = here) {
  const result = spawnSync(bin, args, { cwd, stdio: 'inherit' });
  if (result.status !== 0) {
    throw new Error(`${bin} ${args.join(' ')} failed (${result.status})`);
  }
}

function ffmpeg(args) {
  run('ffmpeg', ['-y', ...args], repo);
}

function prepareCss() {
  const tokens = readFileSync(path.join(web, 'src/styles/tokens.css'), 'utf8').replace(
    /@import url\([^)]+\);\s*/,
    '',
  );
  writeFileSync(path.join(heroDir, 'tokens.css'), tokens);
  run(
    path.join(web, 'node_modules/.bin/tailwindcss'),
    [
      '-c',
      path.join(web, 'tailwind.config.js'),
      '-i',
      path.join(web, 'src/index.css'),
      '-o',
      path.join(heroDir, 'tailwind.css'),
    ],
    web,
  );
  const publicDir = path.join(here, 'public');
  mkdirSync(publicDir, { recursive: true });
  for (const file of ['logo.webp', 'logo@2x.webp', 'logo-dark.webp', 'logo-dark@2x.webp']) {
    copyFileSync(path.join(web, 'public', file), path.join(publicDir, file));
  }
}

function still(id, png) {
  run(path.join(here, 'node_modules/.bin/remotion'), [
    'still',
    path.join(here, 'src/index.ts'),
    id,
    png,
    '--frame=0',
    '--public-dir=public',
    '--overwrite',
  ]);
}

function renderVideo(id, mp4) {
  run(path.join(here, 'node_modules/.bin/remotion'), [
    'render',
    path.join(here, 'src/index.ts'),
    id,
    mp4,
    '--codec=h264',
    '--crf=20',
    '--concurrency=1',
    '--public-dir=public',
    '--overwrite',
  ]);
}

function toWebp(png, webp, crop) {
  const args = ['-i', png];
  if (crop) args.push('-vf', `crop=${crop}`);
  args.push('-c:v', 'libwebp', '-quality', '86', '-compression_level', '6', webp);
  ffmpeg(args);
}

function cropVideo(input, output, crop, codec) {
  const args = ['-i', input];
  if (crop) args.push('-vf', `crop=${crop}`);
  if (codec === 'webm') {
    args.push('-c:v', 'libvpx-vp9', '-crf', '32', '-b:v', '0', '-an', output);
  } else {
    args.push('-c:v', 'libx264', '-crf', '20', '-pix_fmt', 'yuv420p', '-an', '-movflags', '+faststart', output);
  }
  ffmpeg(args);
}

mkdirSync(docsDir, { recursive: true });
prepareCss();

const only = process.env.DOCS_MEDIA_ONLY;
const stills = only ? STILLS.filter((item) => item.file === only || item.id === only) : STILLS;
const videos = only ? VIDEOS.filter((item) => item.file === only || item.id === only) : only ? [] : VIDEOS;

try {
  for (const shot of stills) {
    const png = path.join(scratch, `${shot.file}.png`);
    still(shot.id, png);
    toWebp(png, path.join(docsDir, `${shot.file}.webp`), process.env.DOCS_FULL === '1' ? null : shot.crop);
    console.log(`docs-media: wrote ${shot.file}.webp`);
  }

  for (const clip of videos) {
    const raw = path.join(scratch, `${clip.file}-raw.mp4`);
    renderVideo(clip.id, raw);
    const crop = process.env.DOCS_FULL === '1' ? null : clip.crop;
    const mp4 = path.join(docsDir, `${clip.file}.mp4`);
    const webm = path.join(docsDir, `${clip.file}.webm`);
    cropVideo(raw, mp4, crop, 'mp4');
    cropVideo(mp4, webm, null, 'webm');
    const posterPng = path.join(scratch, `${clip.file}-poster.png`);
    ffmpeg(['-i', mp4, '-vf', `select=eq(n\\,${clip.posterFrame})`, '-frames:v', '1', posterPng]);
    toWebp(posterPng, path.join(docsDir, `${clip.file}.webp`), null);
    console.log(`docs-media: wrote ${clip.file}.{mp4,webm,webp}`);
  }
} finally {
  if (process.env.DOCS_KEEP_SCRATCH !== '1') {
    rmSync(scratch, { recursive: true, force: true });
  } else {
    console.log(`docs-media: scratch ${scratch}`);
  }
}
