#!/usr/bin/env node
/**
 * QA for docs media: dark-theme luma, blank frames, and video flicker/cuts.
 */
import { spawnSync } from 'node:child_process';
import { readdirSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const docsDir = path.resolve(here, '../../website/public/assets/docs');

const STILLS = [
  'new-agent.webp',
  'backlog-ticket.webp',
  'model-picker.webp',
  'plugin-marketplace.webp',
  'sign-in-card.webp',
  'browser-sign-in.webp',
  'plan-review.webp',
  'design-options.webp',
  'diff-review.webp',
  'qa-evidence.webp',
  'ticket-card.webp',
  'knowledge-base.webp',
];

const VIDEOS = [
  {
    name: 'board-workflow.mp4',
    borders: [
      { crop: '120:36:1292:104', start: 0, end: 15 },
      { crop: '88:36:1328:8', start: 0, end: 15 },
    ],
  },
  {
    name: 'plan-and-design.mp4',
    borders: [
      { crop: '190:44:156:724', start: 50, end: 60 },
      { crop: '280:36:820:860', start: 163, end: 168 },
    ],
  },
  {
    name: 'diff-and-accept.mp4',
    borders: [
      { crop: '140:44:1270:24', start: 0, end: 16 },
      { crop: '96:44:812:456', start: 134, end: 146 },
    ],
  },
];

function fail(message) {
  console.error(`docs-media-qa: ${message}`);
  process.exit(1);
}

function ffmpeg(args) {
  const result = spawnSync('ffmpeg', args, { encoding: 'utf8' });
  return `${result.stdout ?? ''}${result.stderr ?? ''}`;
}

function yavgValues(out) {
  return [...out.matchAll(/lavfi\.signalstats\.YAVG=([0-9.eE+-]+)/g)].map((match) => Number(match[1]));
}

function meanLuma(file) {
  const out = ffmpeg(['-i', file, '-vf', 'signalstats,metadata=print:key=lavfi.signalstats.YAVG', '-f', 'null', '-']);
  const values = yavgValues(out);
  if (!values.length) fail(`no YAVG for ${file}`);
  return values.reduce((sum, value) => sum + value, 0) / values.length;
}

function frameLumas(file) {
  const out = ffmpeg(['-i', file, '-vf', 'signalstats,metadata=print:key=lavfi.signalstats.YAVG', '-f', 'null', '-']);
  return yavgValues(out);
}

function sceneCuts(file) {
  const out = ffmpeg(['-i', file, '-vf', "select='gt(scene,0.03)',showinfo", '-f', 'null', '-']);
  return [...out.matchAll(/pts_time:([0-9.]+)/g)].map((match) => Number(match[1]));
}

function flashFrames(file) {
  const out = ffmpeg([
    '-i',
    file,
    '-vf',
    'tblend=all_mode=difference,signalstats,metadata=print:key=lavfi.signalstats.YAVG',
    '-f',
    'null',
    '-',
  ]);
  return yavgValues(out);
}

function borderFlicker(file, crop, start, end) {
  const out = ffmpeg([
    '-i',
    file,
    '-vf',
    `select='between(n,${start},${end})',crop=${crop},tblend=all_mode=difference,signalstats,metadata=print:key=lavfi.signalstats.YAVG`,
    '-fps_mode',
    'vfr',
    '-f',
    'null',
    '-',
  ]);
  return yavgValues(out);
}

const present = new Set(readdirSync(docsDir));
for (const name of STILLS) {
  if (!present.has(name)) fail(`missing ${name}`);
  const file = path.join(docsDir, name);
  const luma = meanLuma(file);
  if (!(luma < 85)) fail(`${name} mean luma ${luma.toFixed(1)} is not dark`);
  if (luma < 4) fail(`${name} looks blank (luma ${luma.toFixed(1)})`);
  console.log(`docs-media-qa: ${name} luma ${luma.toFixed(1)}`);
}

for (const clip of VIDEOS) {
  const name = clip.name;
  if (!present.has(name)) fail(`missing ${name}`);
  const file = path.join(docsDir, name);
  const lumas = frameLumas(file);
  if (lumas.length < 30) fail(`${name} has too few frames (${lumas.length})`);
  for (let i = 1; i < lumas.length; i += 1) {
    const jump = Math.abs(lumas[i] - lumas[i - 1]);
    if (jump > 18) fail(`${name} frame ${i} luma jump ${jump.toFixed(1)}`);
  }
  const cuts = sceneCuts(file);
  if (cuts.length) fail(`${name} unexpected scene cuts at ${cuts.join(', ')}`);
  const diffs = flashFrames(file);
  for (let i = 1; i < diffs.length - 1; i += 1) {
    if (diffs[i] > 8 && diffs[i] > diffs[i - 1] * 2.4 && diffs[i] > diffs[i + 1] * 2.4) {
      fail(`${name} frame ${i} looks like a single-frame flash (diff ${diffs[i].toFixed(1)})`);
    }
  }
  for (const region of clip.borders) {
    const edges = borderFlicker(file, region.crop, region.start, region.end);
    if (edges.length < 3) fail(`${name} crop ${region.crop} produced too few border frames`);
    for (let i = 1; i < edges.length - 1; i += 1) {
      if (edges[i] > 6 && edges[i] > edges[i - 1] * 3 && edges[i] > edges[i + 1] * 3) {
        fail(
          `${name} crop ${region.crop} frame ${region.start + i} looks like border flicker (diff ${edges[i].toFixed(1)})`,
        );
      }
    }
    const peak = Math.max(...edges);
    if (peak > 4) {
      fail(`${name} crop ${region.crop} border changed during a hold (diff ${peak.toFixed(2)})`);
    }
  }
  const mean = lumas.reduce((sum, value) => sum + value, 0) / lumas.length;
  if (!(mean < 85)) fail(`${name} mean luma ${mean.toFixed(1)} is not dark`);
  console.log(`docs-media-qa: ${name} frames ${lumas.length} luma ${mean.toFixed(1)}`);
}

for (const extra of ['board-workflow.webm', 'plan-and-design.webm', 'diff-and-accept.webm', 'board-workflow.webp', 'plan-and-design.webp', 'diff-and-accept.webp']) {
  if (!present.has(extra)) fail(`missing ${extra}`);
}

for (const name of ['board-workflow.webp', 'plan-and-design.webp', 'diff-and-accept.webp']) {
  const luma = meanLuma(path.join(docsDir, name));
  if (!(luma < 85)) fail(`${name} mean luma ${luma.toFixed(1)} is not dark`);
  if (luma < 4) fail(`${name} looks blank (luma ${luma.toFixed(1)})`);
  console.log(`docs-media-qa: ${name} luma ${luma.toFixed(1)}`);
}

console.log('docs-media-qa: ok');
