// pnpm clean      removes build outputs.
// pnpm clean:all  also removes dependencies, caches, downloaded models, and saved audio.
import { rmSync, existsSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';

const root = new URL('..', import.meta.url).pathname;
const all = process.argv.includes('--all');
const home = homedir();
const outputs = [
  'apps/desktop/dist', 'apps/site/dist', 'packages/font/dist', 'packages/font/preview', 'packages/art/preview', 'packages/ui/preview',
  'target/debug/bundle', 'target/release', 'apps/desktop/src-tauri/binaries',
].map((p) => join(root, p));
const heavy = [
  join(root, 'target'), join(root, 'node_modules'), join(root, 'apps/desktop/node_modules'), join(root, 'apps/site/node_modules'),
  join(root, 'packages/ui/node_modules'), join(root, 'packages/font/node_modules'), join(root, 'packages/art/node_modules'),
  join(root, 'apps/desktop/engine/.build'),
  join(home, 'Library/Application Support/FlowShip/models'),
  join(home, 'Library/Caches/FlowShip'),
];
let freed = 0;
for (const p of all ? [...outputs, ...heavy] : outputs) {
  if (existsSync(p)) {
    rmSync(p, { recursive: true, force: true });
    freed++;
    console.log(`removed ${p}`);
  }
}
console.log(freed ? `Done. Removed ${freed} folder(s).` : 'Nothing to remove.');
if (all) console.log('Run pnpm install to restore dependencies. Models download again on first use.');
