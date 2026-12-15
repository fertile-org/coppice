import { spawnSync } from 'node:child_process';
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const repo = path.resolve(here, '../..');
const web = path.join(repo, 'web');
const assets = path.join(repo, 'website/public/assets');
const heroDir = path.join(here, 'src/hero');

const tokens = readFileSync(path.join(web, 'src/styles/tokens.css'), 'utf8').replace(
  /@import url\([^)]+\);\s*/,
  '',
);
writeFileSync(path.join(heroDir, 'tokens.css'), tokens);

const tailwind = spawnSync(
  path.join(web, 'node_modules/.bin/tailwindcss'),
  [
    '-c',
    path.join(web, 'tailwind.config.js'),
    '-i',
    path.join(web, 'src/index.css'),
    '-o',
    path.join(heroDir, 'tailwind.css'),
  ],
  { cwd: web, stdio: 'inherit' },
);
if (tailwind.status !== 0) process.exit(tailwind.status ?? 1);

const publicDir = path.join(here, 'public');
mkdirSync(publicDir, { recursive: true });
for (const file of ['logo.webp', 'logo@2x.webp', 'logo-dark.webp', 'logo-dark@2x.webp']) {
  copyFileSync(path.join(web, 'public', file), path.join(publicDir, file));
}

const bin = path.join(here, 'node_modules/.bin/remotion');
const entry = path.join(here, 'src/index.ts');
const stillFrame = process.env.HERO_STILL;

if (stillFrame) {
  const png = path.join(repo, `hero-still-${stillFrame}.png`);
  const still = spawnSync(
    bin,
    ['still', entry, 'Marketing', png, `--frame=${stillFrame}`, '--public-dir=public', '--overwrite'],
    { cwd: here, stdio: 'inherit' },
  );
  process.exit(still.status ?? 1);
}

const mp4 = path.join(assets, 'marketing.mp4');
const render = spawnSync(
  bin,
  ['render', entry, 'Marketing', mp4, '--codec=h264', '--crf=28', '--public-dir=public', '--overwrite'],
  { cwd: here, stdio: 'inherit' },
);
if (render.status !== 0) process.exit(render.status ?? 1);

const webm = path.join(assets, 'marketing.webm');
const gif = path.join(assets, 'marketing.gif');
const gifReadme = path.join(repo, 'static/marketing.gif');
const poster = path.join(assets, 'hero-screenshot.png');

function ffmpeg(args) {
  const result = spawnSync('ffmpeg', ['-y', ...args], { stdio: 'inherit' });
  if (result.status !== 0) process.exit(result.status ?? 1);
}

ffmpeg(['-i', mp4, '-c:v', 'libvpx-vp9', '-crf', '36', '-b:v', '0', '-an', webm]);
ffmpeg([
  '-i',
  mp4,
  '-vf',
  'fps=8,scale=960:-1:flags=lanczos,split[s0][s1];[s0]palettegen=stats_mode=diff:max_colors=80[p];[s1][p]paletteuse=dither=bayer:bayer_scale=4',
  '-loop',
  '0',
  gif,
]);
ffmpeg(['-i', gif, '-c', 'copy', gifReadme]);
// Board with the new ticket, before the drawer covers it.
// Board with the new ticket, before the drawer covers it.
ffmpeg(['-i', mp4, '-vf', 'select=eq(n\\,30)', '-frames:v', '1', poster]);

const website = path.join(repo, 'website');
const images = spawnSync('npm', ['run', 'web:images'], { cwd: website, stdio: 'inherit' });
if (images.status !== 0) process.exit(images.status ?? 1);
const og = spawnSync('npm', ['run', 'og:image'], { cwd: website, stdio: 'inherit' });
if (og.status !== 0) process.exit(og.status ?? 1);

console.log('marketing tour written to website/public/assets and static/marketing.gif');
