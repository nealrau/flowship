#!/usr/bin/env node
// Runs the acceptance checks in owner/flow-upgrade/status.json and records each
// result there, so a check is never marked verified without having run.
//   node scripts/acceptance.mjs            every check that has a command
//   node scripts/acceptance.mjs --idea 4   one idea
//   node scripts/acceptance.mjs --id 4.2   one check
//   node scripts/acceptance.mjs --list     print the table, run nothing
import { spawnSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const file = join(root, 'owner/flow-upgrade/status.json');
const status = JSON.parse(readFileSync(file, 'utf8'));
const args = process.argv.slice(2);
const value = (flag) => (args.includes(flag) ? args[args.indexOf(flag) + 1] : undefined);
const idea = value('--idea');
const id = value('--id');
const list = args.includes('--list');
const env = { ...process.env, PATH: `${homedir()}/.cargo/bin:${homedir()}/Library/Python/3.9/bin:${process.env.PATH}` };

let failed = 0;
const rows = [];
for (const entry of status.ideas) {
  if (idea !== undefined && String(entry.idea) !== idea) continue;
  for (const check of entry.checks) {
    if (id !== undefined && check.id !== id) continue;
    if (!list && check.command) {
      // `pnpm test -- <filter>` hands the filter to vitest after a bare `--`, where vitest ignores it and
      // runs every test, so a check could pass with no matching test. The direct form fails when nothing matches.
      check.command = check.command.replace(/pnpm --filter @flowship\/desktop test -- (\S+)/g, 'pnpm --filter @flowship/desktop exec vitest run $1');
      const start = Date.now();
      // The app crate is heavy: one such build at a time across all worktrees (scripts/heavy.sh).
      const heavy = /-p flowship(\s|$)/.test(check.command) || /build:app/.test(check.command);
      // The whole-product checks (idea 0) build everything, so they may wait and run long.
      const long = entry.idea === 0 ? '3600' : undefined;
      const slotEnv = { ...env, FLOWSHIP_HEAVY_WAIT: process.env.FLOWSHIP_HEAVY_WAIT ?? long ?? '200', FLOWSHIP_HEAVY_RUN: process.env.FLOWSHIP_HEAVY_RUN ?? long ?? '380' };
      const run = spawnSync('sh', heavy ? ['scripts/heavy.sh', 'sh', '-c', check.command] : ['-c', check.command], { cwd: root, env: slotEnv, encoding: 'utf8', timeout: 130 * 60 * 1000, maxBuffer: 64 * 1024 * 1024 });
      const output = `${run.stdout ?? ''}${run.stderr ?? ''}`;
      // A cargo filter that matches no test exits 0: that is not a pass.
      const ranNothing = /cargo test/.test(check.command) && !/test result: ok\. [1-9]/.test(output);
      const ok = run.status === 0 && !ranNothing;
      // An owner check's command is the real thing (real Stripe test mode, a real release). Without the
      // owner's input it cannot pass here: that is "needs owner action", not a failure of the code.
      check.result = ok ? 'verified' : check.kind === 'owner' ? 'needs owner action' : 'failed';
      check.exit = run.status;
      check.seconds = Math.round((Date.now() - start) / 1000);
      check.ranAt = new Date().toISOString();
      if (ranNothing && run.status === 0) check.note = 'The command ran no test.';
      else if (!ok) check.note = output.trim().split('\n').slice(-6).join(' | ').slice(0, 600);
      else delete check.note;
      if (run.status === 75) check.note = 'Both build slots stayed busy. Nothing ran. Run this check again.';
      if (run.status === 124) check.note = 'Stopped by the build slot: the command did not finish in time (a test that hangs?).';
      if (!ok && check.kind !== 'owner') failed += 1;
      // Saved after every check, so a run that is cut short keeps what it proved.
      writeFileSync(file, `${JSON.stringify(status, null, 2)}\n`);
    }
    rows.push(`${check.id.padEnd(5)} ${check.result.padEnd(18)} ${check.kind.padEnd(8)} ${check.proves.slice(0, 90)}`);
  }
}
if (!list) writeFileSync(file, `${JSON.stringify(status, null, 2)}\n`);
console.log(rows.join('\n'));
process.exit(failed > 0 ? 1 : 0);
