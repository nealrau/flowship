// Design rules from the brief and the user, enforced in CI:
// no em dashes in app, site, packages, or README; no emojis anywhere we ship.
// Research notes quote outside sources and are excluded.
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join, relative } from 'node:path';

const root = new URL('..', import.meta.url).pathname;
const include = ['apps', 'packages', 'crates', 'README.md', 'CONTRIBUTING.md', 'CHANGELOG.md', 'docs/design', 'docs/decisions.md', 'docs/plan.md', '.github'];
const skipDirs = new Set(['node_modules', 'dist', 'target', '.build', 'preview', '.vite', 'binaries', 'research']);
const exts = /\.(tsx?|jsx?|mjs|css|html|md|rs|swift|json|ya?ml|txt|glyphs)$/;
// Pictographic emoji ranges (not box drawing, arrows, or keyboard symbols the font needs).
const emoji = /[\u{1F000}-\u{1FAFF}\u{2600}-\u{26FF}\u{2700}-\u{27BF}\u{1F900}-\u{1F9FF}\u{FE0F}]/u;
const emDash = /—/;
const allowEmDashIn = new Set(['crates/flowship-core/src/edits.rs']); // only as an escaped output char for the spoken "em dash" command
const problems = [];

function walk(p) {
  const st = statSync(p, { throwIfNoEntry: false });
  if (!st) return;
  if (st.isDirectory()) {
    for (const e of readdirSync(p)) if (!skipDirs.has(e)) walk(join(p, e));
    return;
  }
  if (!exts.test(p)) return;
  const rel = relative(root, p);
  const lines = readFileSync(p, 'utf8').split('\n');
  lines.forEach((line, i) => {
    if (emDash.test(line) && !allowEmDashIn.has(rel)) problems.push(`${rel}:${i + 1}: em dash`);
    const m = emoji.exec(line);
    if (m && !/[✓✗]/.test(m[0])) problems.push(`${rel}:${i + 1}: emoji ${JSON.stringify(m[0])}`);
  });
}
for (const p of include) walk(join(root, p));
if (problems.length) {
  console.error(problems.slice(0, 200).join('\n'));
  console.error(`\n${problems.length} banned character(s) found.`);
  process.exit(1);
}
console.log('No em dashes or emojis found.');
