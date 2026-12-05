// The live database test (a lead check, never automatic): every op of the
// store interface through the remote store against the real database, with
// ids that start with "test-", and the same scenario on the SQLite store with
// the same fixed clock; both must give equal results step by step. At the end
// purge_test removes every row of the run, and a second purge finds nothing.
// For the run the lead switches the token's role to "test" (the only role that
// may run every op, purge_test among them) and back afterwards. It runs only
// when asked, from the repository's top, with .env.cloud-test there:
//   FLOWSHIP_REMOTE_LIVE=yes node --env-file=.env.cloud-test --test services/cloud/test/remote-live.test.mjs
// It reaches only the database, never Stripe, Google or a model provider, and
// prints no setting's value. The network guard lets fetch reach exactly the
// database's host, and nothing at all when the test is skipped.

import { onlyHosts } from './guard.mjs';
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { randomBytes } from 'node:crypto';
import { remoteStorage } from '../src/config.mjs';
import { remoteStore } from '../src/db-remote.mjs';
import { openDb, sqliteStore } from '../src/db.mjs';
import { storeScenario } from './scenario.mjs';

const settings = remoteStorage(process.env);
const asked = process.env.FLOWSHIP_REMOTE_LIVE === 'yes';
// The network: exactly the database's host when asked to run, nothing else (not even this computer).
onlyHosts(asked && settings ? [new URL(settings.url).hostname] : []);
const why = !asked ? 'set FLOWSHIP_REMOTE_LIVE=yes to run it' : !settings ? 'SUPABASE_URL, SUPABASE_PUBLISHABLE_KEY and FLOWSHIP_DB_TOKEN are not all set' : '';

// Never hangs: the whole test stops after two minutes.
setTimeout(() => {
  console.error('The live database test ran for over 120 s, so it was stopped.');
  process.exit(1);
}, 120_000).unref();

test(`the real database and the SQLite store give the same results, step by step${why ? ` (skipped: ${why})` : ''}`, { skip: why || false }, async () => {
  const prefix = `test-${randomBytes(6).toString('hex')}-`;
  const remote = remoteStore(settings);
  assert.deepEqual(await remote.ping(), { ok: true }, 'the door answers with the token');
  const live = await storeScenario(remote, prefix);
  const local = await storeScenario(sqliteStore(openDb(':memory:')), prefix);
  assert.equal(live.steps.length, local.steps.length);
  const differ = [];
  for (let i = 0; i < local.steps.length; i++) {
    try {
      assert.deepStrictEqual(live.steps[i], local.steps[i]);
    } catch {
      differ.push(`step ${i} (${local.steps[i][0]}): database ${JSON.stringify(live.steps[i][1])}, SQLite ${JSON.stringify(local.steps[i][1])}`);
    }
  }
  // Every row of this run goes, and nothing of its prefix is left: a second purge removes nothing.
  const removed = await remote.purgeTest(prefix);
  const again = await remote.purgeTest(prefix);
  console.log(`Compared ${local.steps.length} steps with the prefix ${prefix}; purge_test removed ${removed} rows, then ${again}.`);
  assert.deepEqual(differ, [], differ.join('\n'));
  assert.ok(removed > 0, 'the run had rows to remove');
  assert.equal(again, 0, 'nothing of the run is left');
  assert.equal(await remote.accountById(`${prefix}acct-1`), null);
  assert.deepEqual(await remote.usageFor(`${prefix}acct-1`), []);
});
