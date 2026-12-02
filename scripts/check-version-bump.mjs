// Fails a PR into master unless apps/desktop/package.json's version is greater than master's.
// Every merge into master ships an update, so every merge needs a new version.
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';

const base = process.argv[2] ?? 'origin/master';
const parse = (v) => {
  const m = /^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?$/.exec(v.trim());
  if (!m) throw new Error(`not a semver version: ${v}`);
  return { nums: [Number(m[1]), Number(m[2]), Number(m[3])], pre: m[4] ?? '' };
};
const greater = (a, b) => {
  for (let i = 0; i < 3; i++) if (a.nums[i] !== b.nums[i]) return a.nums[i] > b.nums[i];
  if (a.pre === b.pre) return false;
  if (!a.pre) return true; // 1.2.0 > 1.2.0-dev.4
  if (!b.pre) return false;
  return a.pre > b.pre;
};
const head = JSON.parse(readFileSync('apps/desktop/package.json', 'utf8')).version;
let prev;
try {
  prev = JSON.parse(execFileSync('git', ['show', `${base}:apps/desktop/package.json`], { encoding: 'utf8' })).version;
} catch {
  console.log(`No ${base} version found; first release is ${head}.`);
  process.exit(0);
}
if (!greater(parse(head), parse(prev))) {
  console.error(`Version must increase for a merge into master: ${prev} -> ${head}. Bump apps/desktop/package.json and add a CHANGELOG.md entry.`);
  process.exit(1);
}
console.log(`Version bump ok: ${prev} -> ${head}`);
