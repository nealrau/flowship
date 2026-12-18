// Ghost mode was called Ninja. The old name stays only where it is meant to:
// the aliases that keep old settings, old spoken habits, and older apps working,
// their tests, the hidden search keyword, and history (decisions, changelog,
// research). Anywhere else, "ninja" is a leftover from the rename.
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const root = new URL('..', import.meta.url).pathname;
// Files where the old name is intentional.
const allowFiles = new Set([
  'crates/flowship-core/src/wake.rs', // "in ninja mode" still picks Ghost, and its test
  'apps/desktop/src-tauri/src/settings.rs', // serde alias for old settings files, and its test
  'crates/flowship-mcp/src/render.rs', // an older app's "ninja" status is passed on as "ghost", and its test
  'crates/flowship-mcp/tests/relay.rs', // the same, end to end
  'apps/desktop/src/routes/main/routes.ts', // hidden search keyword
  'apps/desktop/src/routes/main/routes.test.ts', // its test: the old name still finds the page
  'docs/decisions.md',
  'CHANGELOG.md',
  'scripts/check-ghost-rename.mjs',
]);
const allowDirs = ['docs/research/', 'docs/flow-upgrade/', '.claude/agents/'];
const word = /ninja/i;
const problems = [];

const files = execFileSync('git', ['ls-files', '-z'], { cwd: root, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 })
  .split('\0')
  .filter(Boolean);
for (const rel of files) {
  if (allowFiles.has(rel) || allowDirs.some((d) => rel.startsWith(d))) continue;
  let text;
  try {
    text = readFileSync(join(root, rel), 'utf8');
  } catch {
    continue; // removed in the work tree, or not a file
  }
  if (text.includes('\0')) continue; // binary
  text.split('\n').forEach((line, i) => {
    if (word.test(line)) problems.push(`${rel}:${i + 1}: ${line.trim().slice(0, 120)}`);
  });
}
if (problems.length) {
  console.error(problems.slice(0, 200).join('\n'));
  console.error(`\n${problems.length} line(s) still say "ninja". Ghost mode is the name now; aliases belong in the allowlist in this script.`);
  process.exit(1);
}
console.log('No leftover Ninja names found.');
