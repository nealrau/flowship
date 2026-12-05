// Check 8.12, the owner's own Premium (lead decision L32): an account can be
// given Premium without Stripe (scripts/grant.mjs). A granted account is
// Premium for the service and the app (the account answer says so, and that
// it is a grant), is not offered "Manage plan" and cannot buy a second plan;
// a grant never touches Stripe; revoking it ends Premium at once unless a paid
// plan is active. In test mode and in live mode, against the stand-ins.
//   node --test services/cloud/test/grants.test.mjs

import { test, describe, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { startAll, appSignIn, premiumAccount, authed, NO_NETWORK } from './fakes.mjs';
import { ACCOUNT_ID, parseArgs, runGrant, storeLabel } from '../scripts/grant.mjs';
import { reportLines } from '../scripts/usage-report.mjs';
import { PLAN } from '../src/plan.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const script = join(here, '..', 'scripts', 'grant.mjs');

for (const [mode, storage] of [['test', 'sqlite'], ['live', 'sqlite'], ['live', 'remote']]) {
  describe(`grants, Stripe ${mode} mode, the ${storage} store`, () => {
    let env;
    before(async () => {
      env = await startAll({}, { mode, storage });
    });
    after(async () => env.close());

    const accountOf = async (token) => (await fetch(`${env.url}/account`, { headers: authed(token) })).json();
    const chat = (token) => fetch(`${env.url}/v1/chat/completions`, { method: 'POST', headers: authed(token), body: JSON.stringify({ model: 'flow-clipper', messages: [{ role: 'user', content: 'Hi' }] }) });
    const stripeCalls = () => env.stripe.requests.length;

    test('the account answer carries the account number, the one a grant uses', async () => {
      const { token } = await appSignIn(env, { sub: `grant-number-${mode}` });
      const a = await accountOf(token);
      assert.match(a.account, ACCOUNT_ID);
      assert.equal(a.grant, false);
      assert.equal(a.plan, 'free');
    });

    test('a grant gives Premium at once, says so, offers no Manage plan or purchase, and never touches Stripe', async () => {
      const { token } = await appSignIn(env, { sub: `grant-owner-${mode}` });
      const { account } = await accountOf(token);
      const before = stripeCalls();
      const done = await runGrant(env.ownerStore, ['--account', account, '--note', 'Owner account'], env.clock.now());
      assert.equal(done.code, 0, done.lines.join('\n'));
      assert.equal(stripeCalls(), before, 'the grant made no Stripe request');
      const a = await accountOf(token);
      assert.deepEqual({ plan: a.plan, grant: a.grant, canManage: a.canManage }, { plan: 'premium', grant: true, canManage: false });
      const res = await chat(token);
      assert.equal(res.status, 200, 'the models are open to it');
      await res.arrayBuffer();
      const buy = await fetch(`${env.url}/billing/checkout`, { method: 'POST', headers: authed(token) });
      assert.equal(buy.status, 409);
      assert.equal((await buy.json()).error.message, 'Premium is already active on this account, given by FlowShip.');
      assert.equal(stripeCalls(), before, 'a refused purchase made no Stripe request either');
      // Revoking ends it at once.
      const revoked = await runGrant(env.ownerStore, ['--revoke', '--account', account]);
      assert.equal(revoked.code, 0);
      assert.match(revoked.lines[0], /Premium has ended for it\./);
      assert.equal((await accountOf(token)).plan, 'free');
      assert.equal((await chat(token)).status, 402);
      assert.equal(stripeCalls(), before);
    });

    test('revoking a grant keeps Premium while a paid plan is active, and Manage plan is offered for the paid plan', async () => {
      const token = await premiumAccount(env, `grant-paid-${mode}`);
      const { account } = await accountOf(token);
      assert.equal((await runGrant(env.ownerStore, ['--account', account, '--note', 'Thank-you month'])).code, 0);
      const both = await accountOf(token);
      assert.deepEqual({ plan: both.plan, grant: both.grant, canManage: both.canManage }, { plan: 'premium', grant: true, canManage: true });
      const revoked = await runGrant(env.ownerStore, ['--revoke', '--account', account]);
      assert.match(revoked.lines[0], /Premium stays while its paid plan lasts\./);
      assert.equal((await accountOf(token)).plan, 'premium');
    });

    test('the revoke message uses the service\u2019s own test: a paid plan past due beyond the grace does not keep Premium', async () => {
      const token = await premiumAccount(env, `grant-past-due-${mode}`);
      const { account } = await accountOf(token);
      const row = await env.store.accountById(account);
      // The renewal failed longer ago than the grace: the row still says premium, the service says free.
      const since = env.clock.now() - (PLAN.pastDueGraceDays + 1) * 86_400_000;
      await env.store.setSubscription(account, row.subscription_id, 'past_due', true, env.clock.now(), since);
      assert.equal((await env.store.accountById(account)).premium, 1);
      assert.equal((await runGrant(env.ownerStore, ['--account', account, '--note', 'Bridge'], env.clock.now())).code, 0);
      const revoked = await runGrant(env.ownerStore, ['--revoke', '--account', account], env.clock.now());
      assert.match(revoked.lines[0], /Premium has ended for it\./);
    });

    test('a wrong number, an unknown account or a missing note does nothing; --list shows the grants', async () => {
      assert.equal((await runGrant(env.ownerStore, ['--account', 'acct_123', '--note', 'x'])).code, 2);
      assert.equal((await runGrant(env.ownerStore, ['--account', `acct_${'0'.repeat(32)}`, '--note', 'x'])).code, 2);
      const { token } = await appSignIn(env, { sub: `grant-list-${mode}` });
      const { account } = await accountOf(token);
      assert.equal((await runGrant(env.ownerStore, ['--account', account])).code, 2, 'a note is needed');
      assert.equal((await runGrant(env.ownerStore, ['--revoke', '--account', account])).code, 2, 'no grant to revoke');
      assert.equal((await runGrant(env.ownerStore, ['--account', account, '--note', 'Listed'])).code, 0);
      const list = await runGrant(env.ownerStore, ['--list']);
      assert.ok(list.lines.some((l) => l.startsWith(account) && l.endsWith('Listed')));
      assert.deepEqual(parseArgs(['--bogus']).problem.split('.')[0], 'Unknown argument --bogus');
      assert.equal(runGrant.constructor.name, 'AsyncFunction', 'every store step is awaited');
    });

    test('the owner\u2019s report runs on the owner\u2019s ops; with the remote store the service\u2019s token may not give grants or read totals', async () => {
      const report = await reportLines(env.ownerStore);
      assert.equal(report.code, 0, report.lines.join('\n'));
      assert.match(report.lines.join('\n'), /Accounts with a grant: +\d+/);
      if (storage !== 'remote') return;
      const { token } = await appSignIn(env, { sub: `grant-role-${mode}` });
      const { account } = await accountOf(token);
      // The service's own token: the door refuses, and the commands say so in one plain sentence.
      assert.deepEqual(await runGrant(env.store, ['--account', account, '--note', 'Not allowed']), { code: 2, lines: ['This token may not do that.'] });
      assert.deepEqual(await reportLines(env.store), { code: 2, lines: ['This token may not do that.'] });
      assert.deepEqual(env.door.refused.slice(-2), [
        { role: 'service', op: 'put_grant' },
        { role: 'service', op: 'totals' },
      ]);
      assert.equal((await accountOf(token)).grant, false, 'nothing was given');
    });

    if (mode === 'live' && storage === 'sqlite') {
      test('as a command on the running service’s database file: the grant takes effect at once, and nothing reaches the network', async () => {
        const { token } = await appSignIn(env, { sub: 'grant-command' });
        const { account } = await accountOf(token);
        const run = (args) => spawnSync(process.execPath, ['--import', NO_NETWORK, script, ...args], { env: { PATH: process.env.PATH, DATABASE_PATH: env.dbPath }, encoding: 'utf8', timeout: 20_000 });
        const given = run(['--account', account, '--note', 'Owner account']);
        assert.equal(given.status, 0, given.stderr);
        assert.match(given.stdout, /has Premium by grant from now on \(Owner account\)\. Nothing was sent to Stripe\./);
        assert.match(given.stdout, new RegExp(`^Store: the SQLite file ${env.dbPath.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}\.$`, 'm'), 'it says which store it wrote to');
        assert.equal((await accountOf(token)).plan, 'premium', 'the running service sees it at once');
        assert.match(run(['--list']).stdout, new RegExp(`^${account}  since \\d{4}-\\d{2}-\\d{2}  Owner account$`, 'm'));
        const wrong = run(['--account', 'nobody', '--note', 'x']);
        assert.equal(wrong.status, 2);
        assert.match(wrong.stderr, /^--account needs an account number/);
      });
    }
  });
}

test('the grant command never loads the Stripe client', () => {
  const text = readFileSync(script, 'utf8');
  const imports = [...text.matchAll(/^import [^'"]*['"]([^'"]+)['"]/gm)].map((m) => m[1]);
  // plan.mjs gives the service's own paid-plan test, and imports nothing.
  assert.deepEqual(imports.sort(), ['../src/config.mjs', '../src/plan.mjs', '../src/store.mjs', 'node:url'].sort());
  assert.doesNotMatch(readFileSync(join(here, '..', 'src', 'plan.mjs'), 'utf8'), /^import /m);
  // The store module loads only a store (db.mjs or db-remote.mjs), never the Stripe client.
  assert.doesNotMatch(readFileSync(join(here, '..', 'src', 'store.mjs'), 'utf8'), /stripe/i);
});

test('the grant command chooses its store as the service does, and names it without the token', () => {
  const remote = { SUPABASE_URL: 'https://db.flowship.example', SUPABASE_PUBLISHABLE_KEY: 'sb_publishable_standin', FLOWSHIP_DB_TOKEN: 'door-token-standin-0123456789abcdef0123456789' };
  assert.equal(storeLabel(remote), 'the remote store at db.flowship.example');
  assert.equal(storeLabel({ DATABASE_PATH: '/data/cloud.sqlite' }), 'the SQLite file /data/cloud.sqlite');
  const partial = spawnSync(process.execPath, ['--import', NO_NETWORK, script, '--list'], { env: { PATH: process.env.PATH, SUPABASE_URL: remote.SUPABASE_URL }, encoding: 'utf8', timeout: 20_000 });
  assert.equal(partial.status, 2);
  assert.match(partial.stderr, /^Refused to start: the remote store needs SUPABASE_URL, SUPABASE_PUBLISHABLE_KEY and FLOWSHIP_DB_TOKEN together/);
});
