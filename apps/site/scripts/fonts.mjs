// Runs the Inkstep font build before the site starts or builds: the font
// package's build:assets script (the convention the root `pnpm dev` uses), or
// its build script. The site imports packages/font/dist/inkstep.css only if it
// exists, so a missing or failing font build never stops the site: it falls
// back to the theme's system stacks and says so here.
import { spawnSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const fontDir = join(here, '..', '..', '..', 'packages', 'font');
const pkgPath = join(fontDir, 'package.json');

if (!existsSync(pkgPath)) {
  console.log('[site] packages/font is missing; using fallback fonts.');
  process.exit(0);
}

const pkg = JSON.parse(readFileSync(pkgPath, 'utf8'));
const script = pkg.scripts?.['build:assets'] ? 'build:assets' : pkg.scripts?.build ? 'build' : null;
if (!script) {
  console.log('[site] packages/font has no build script; using fallback fonts.');
  process.exit(0);
}

// Prefer the pnpm that launched us (npm_execpath), then pnpm on PATH.
const execPath = process.env.npm_execpath;
const [cmd, args] = execPath && /pnpm/.test(execPath)
  ? [process.execPath, [execPath, 'run', script]]
  : ['pnpm', ['run', script]];

const result = spawnSync(cmd, args, { cwd: fontDir, stdio: 'inherit' });
if (result.status !== 0) {
  console.warn('[site] The font build did not finish; the site uses fallback fonts until it does.');
}
process.exit(0);
