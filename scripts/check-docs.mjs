#!/usr/bin/env node
// Checks that a how-to document is usable: a title, numbered steps that count up from 1 without
// gaps, no leftover TODO markers, and, for known documents, the facts a reader needs.
//
//   node scripts/check-docs.mjs docs/chrome-web-store.md
import { existsSync, readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const repo = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const arg = process.argv[2];
if (!arg) {
  console.error('usage: node scripts/check-docs.mjs <document>');
  process.exit(2);
}
const path = resolve(repo, arg);
const problems = [];
const expect = (ok, message) => {
  if (!ok) problems.push(message);
};

// What each known document must say, so a rewrite cannot drop a step the owner needs.
const MUST_MENTION = {
  'docs/chrome-web-store.md': [
    ['Developer Dashboard', 'where to upload'],
    ['Add new item', 'the button that starts an upload'],
    ['.zip', 'the file to upload'],
    ['node scripts/build-extension.mjs', 'the command that makes the zip'],
    ['Store Listing', 'the listing tab'],
    ['Privacy', 'the privacy tab'],
    ['Permission', 'the permission reasons'],
    ['Submit for Review', 'the last step'],
    ['extensions/chrome/ids.json', 'where the store id goes'],
    ['View public key', 'how to read the store id'],
    ['1280', 'the screenshot size'],
    ['128', 'the icon size'],
  ],
};

if (!existsSync(path)) {
  console.error(`${arg} does not exist`);
  process.exit(1);
}
const text = readFileSync(path, 'utf8');
const lines = text.split('\n');
expect(/^# \S/.test(lines[0] ?? ''), 'the first line must be a title (# ...)');
expect(!/\bTODO\b|\bTBD\b|\bFIXME\b/.test(text), 'leftover TODO, TBD, or FIXME');

// Numbered steps: each list counts 1, 2, 3 and so on; the document needs at least one list of 5.
const lists = [];
let current = null;
for (const line of lines) {
  const m = /^(\d+)\.\s+\S/.exec(line);
  if (m) {
    const n = Number(m[1]);
    if (current && n === current.at(-1) + 1) current.push(n);
    else {
      current = [n];
      lists.push(current);
    }
  } else if (/^#{1,6}\s/.test(line)) current = null;
}
expect(lists.length > 0, 'the document has no numbered steps');
for (const list of lists) expect(list[0] === 1, `a numbered list starts at ${list[0]}, not 1`);
expect(lists.some((l) => l.length >= 5), 'the document needs at least one list of five or more numbered steps');

for (const [word, why] of MUST_MENTION[arg.replace(/^\.\//, '')] ?? []) expect(text.includes(word), `the document should mention "${word}" (${why})`);

if (problems.length) {
  console.error(`${arg} is not ready:\n- ${problems.join('\n- ')}`);
  process.exit(1);
}
console.log(`${arg}: ${lists.length} numbered lists, ${lists.reduce((n, l) => n + l.length, 0)} steps.`);
