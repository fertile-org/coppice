import { spawnSync } from 'node:child_process';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const out = path.resolve(here, '../public/steps');
const entry = path.join(here, 'src/index.ts');
const bin = path.join(here, 'node_modules', '.bin', 'remotion');

const jobs = [
  ['Download', 'download'],
  ['Agents', 'agents'],
  ['Ticket', 'ticket'],
  ['Diff', 'diff'],
];

for (const [id, name] of jobs) {
  const mp4 = path.join(out, `${name}.mp4`);
  const png = path.join(out, `${name}.png`);
  const render = spawnSync(
    bin,
    ['render', entry, id, mp4, '--codec=h264', '--crf=28', '--overwrite'],
    { stdio: 'inherit', cwd: here },
  );
  if (render.status !== 0) process.exit(render.status ?? 1);
  const still = spawnSync(bin, ['still', entry, id, png, '--frame=78', '--overwrite'], {
    stdio: 'inherit',
    cwd: here,
  });
  if (still.status !== 0) process.exit(still.status ?? 1);
}
