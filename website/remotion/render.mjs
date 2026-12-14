import { spawnSync } from 'node:child_process';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const out = path.resolve(here, '../public/steps');
const entry = path.join(here, 'src/index.ts');
const bin = path.join(here, 'node_modules', '.bin', 'remotion');

const jobs = [
  ['Download', 'download', '78', '28'],
  // Poster shows the nine CLIs, with four switched on.
  ['Agents', 'agents', '120', '16'],
  // Poster shows the approved plan, the recommended mockup, and the other two previews.
  ['Ticket', 'ticket', '150', '16'],
  // Poster is the attached line comment, with the pointer on Accept.
  ['Diff', 'diff', '158', '16'],
];

for (const [id, name, frame, crf] of jobs) {
  const mp4 = path.join(out, `${name}.mp4`);
  const png = path.join(out, `${name}.png`);
  const render = spawnSync(
    bin,
    ['render', entry, id, mp4, '--codec=h264', `--crf=${crf}`, '--overwrite'],
    { stdio: 'inherit', cwd: here },
  );
  if (render.status !== 0) process.exit(render.status ?? 1);
  const still = spawnSync(bin, ['still', entry, id, png, `--frame=${frame}`, '--overwrite'], {
    stdio: 'inherit',
    cwd: here,
  });
  if (still.status !== 0) process.exit(still.status ?? 1);
}
