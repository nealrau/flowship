#!/usr/bin/env node
// Checks that docs/privacy.md covers every source of the data map
// (apps/desktop/src-tauri/src/disclosure.rs, `data_map`): each source has a
// row in the doc's "Data map" table that says what is read, where it is
// kept, and whether it can leave the device, matching the app.
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const source = readFileSync(join(root, 'apps/desktop/src-tauri/src/disclosure.rs'), 'utf8');
const doc = readFileSync(join(root, 'docs/privacy.md'), 'utf8');

const body = source.slice(source.indexOf('pub fn data_map('), source.indexOf('#[tauri::command]', source.indexOf('pub fn data_map(')));
const sources = [...body.matchAll(/name: "([^"]+)",[\s\S]*?leaves: Leaves::(\w+)/g)].map((m) => ({ name: m[1], leaves: m[2] }));
if (sources.length === 0) {
  console.error('No data map sources found in disclosure.rs.');
  process.exit(1);
}

const section = doc.split(/^## /m).find((s) => s.startsWith('Data map'));
if (!section) {
  console.error('docs/privacy.md has no "## Data map" section.');
  process.exit(1);
}
const rows = section.split('\n').filter((l) => l.startsWith('|') && !/^\|\s*-/.test(l));
const words = { Never: 'never', AsksFirst: 'asks first', WithYourTask: 'with your task' };
const problems = [];
for (const s of sources) {
  const row = rows.find((r) => r.split('|')[1]?.trim().toLowerCase() === s.name.toLowerCase());
  if (!row) {
    problems.push(`${s.name}: no row in the data map table`);
    continue;
  }
  const cells = row.split('|').map((c) => c.trim());
  if (cells.length < 6 || cells.slice(1, 5).some((c) => !c)) problems.push(`${s.name}: the row needs what is read, where it is kept, and whether it leaves`);
  const leaves = (cells[4] ?? '').toLowerCase();
  if (!leaves.startsWith(words[s.leaves])) problems.push(`${s.name}: the app says "${words[s.leaves]}", the doc says "${cells[4] ?? ''}"`);
}
if (problems.length > 0) {
  console.error(`docs/privacy.md does not match the data map:\n- ${problems.join('\n- ')}`);
  process.exit(1);
}
console.log(`docs/privacy.md covers all ${sources.length} sources of the data map.`);
