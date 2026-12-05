// Check 8.15, the storage interface: the SQLite store and the remote store
// (db-remote.mjs, through a local stand-in of the database's one door) give
// the same results step by step; the remote store sends only the public key
// and the service's token, gives every call 5 seconds, tries a read once more
// and a write never, reports a unique value as a conflict, and a failure names
// the op and the status, never the arguments or the token; the service answers
// a failed storage call with a plain 503. Nothing reaches the network.
//   node --test services/cloud/test/store.test.mjs

import { test, after } from 'node:test';
import assert from 'node:assert/strict';
import { randomBytes } from 'node:crypto';
import { openDb, sqliteStore } from '../src/db.mjs';
import { OPS, STORAGE_TIMEOUT_MS, remoteStore } from '../src/db-remote.mjs';
import { StorageConflict, StorageError } from '../src/store.mjs';
import { STALE_RESERVATION_MS, REQUEST_LIMIT_MS } from '../src/app.mjs';
import { DOOR_KEY, DOOR_TOKEN, fakeDoor, startAll, appSignIn, authed } from './fakes.mjs';
import { storeScenario, T0 } from './scenario.mjs';

const doors = [];
after(async () => Promise.all(doors.map((d) => d.close())));
async function door() {
  const d = await fakeDoor({ store: sqliteStore(openDb(':memory:')) });
  doors.push(d);
  return d;
}
const remoteFor = (d, extra = {}) => remoteStore({ url: d.url, key: d.key, token: d.token, ...extra });

test('the service runs only the ops its token may run: a whole sign-in, purchase, model request and webhook through the door', async () => {
  const { roleOps } = await import('./fakes.mjs');
  const service = roleOps().service;
  // The store interface the service may use is exactly its role's list, plus purge_test for the live test and the owner's ops for the scripts.
  const owner = roleOps().owner;
  const ops = Object.values(OPS).map((s) => s.op);
  assert.deepEqual(ops.filter((op) => !service.includes(op) && !owner.includes(op)), ['purge_test']);
  for (const op of ['bucket', 'set_bucket', 'add_reservation', 'take_reservation', 'reserved_for', 'reservations', 'sticky_get', 'sticky_set']) assert.ok(!ops.includes(op), `${op} is not called by either store`);
  const env = await startAll({}, { storage: 'remote' });
  try {
    const { premiumAccount } = await import('./fakes.mjs');
    const token = await premiumAccount(env, 'roles-premium');
    const res = await fetch(`${env.url}/v1/chat/completions`, { method: 'POST', headers: authed(token), body: JSON.stringify({ model: 'x', messages: [{ role: 'user', content: 'Hi' }] }) });
    assert.equal(res.status, 200, await res.text());
    await fetch(`${env.url}/account`, { headers: authed(token) });
    assert.deepEqual(env.door.refused, [], 'no op outside the service\u2019s list was asked for');
    assert.ok(env.door.calls.every((op) => service.includes(op)), env.door.calls.filter((op) => !service.includes(op)).join(', '));
  } finally {
    await env.close();
  }
});

test('the door answers an op outside the token\u2019s role with 403, which reads "This token may not do that."', async () => {
  const d = await fakeDoor({ store: sqliteStore(openDb(':memory:')), role: 'service' });
  doors.push(d);
  await assert.rejects(() => remoteFor(d).totals(), (error) => error instanceof StorageError && error.status === 403 && error.message.startsWith('This token may not do that.'));
  assert.deepEqual(d.refused, [{ role: 'service', op: 'totals' }]);
});

test('every op of the interface has the same method in both stores', () => {
  const local = sqliteStore(openDb(':memory:'));
  for (const method of Object.keys(OPS)) assert.equal(typeof local[method], 'function', method);
  const ops = Object.values(OPS).map((s) => s.op);
  assert.equal(new Set(ops).size, ops.length, 'one method per op');
});

test('the same scenario gives the same results, step by step, in the SQLite store and through the door', async () => {
  const prefix = `test-${randomBytes(6).toString('hex')}-`;
  const local = await storeScenario(sqliteStore(openDb(':memory:')), prefix);
  const d = await door();
  const remote = await storeScenario(remoteFor(d), prefix);
  assert.equal(remote.steps.length, local.steps.length);
  for (let i = 0; i < local.steps.length; i++) assert.deepStrictEqual(remote.steps[i], local.steps[i], `step ${i}: ${local.steps[i][0]}`);
  // The steps the comparison is about, as the SQL defines them.
  const at = (name) => local.steps.find(([s]) => s === name)[1];
  assert.equal(at('insert_account, same subject'), 'conflict');
  assert.deepEqual(at('reserve 0.5, must wait'), { ok: false, waitMs: 8640000, level: 1, reserved: 0.6, running: 2, recovered: 0 });
  assert.equal(at('reserve 1.5, too large').tooLarge, true);
  assert.deepEqual(at('settle r-1, above its reservation, with usage'), { charged: 0.45, overage: 0.15, level: 0.55 });
  assert.equal(at('settle r-1, again'), null);
  assert.equal(at('reserve 0.01, charging what is stale').recovered, 1);
  assert.deepEqual([at('rate_hit 1'), at('rate_hit 2'), at('rate_hit 3, over'), at('rate_hit, a new window')], [true, true, false, true]);
  assert.deepEqual([at('lease_take a'), at('lease_take b, held'), at('lease_take a, again'), at('lease_release b, not its holder'), at('lease_take b, after it ran out')], [true, false, true, false, true]);
  assert.deepEqual([at('take_state, again'), at('take_code, again'), at('record_event, again')], [null, null, false]);
  assert.equal(at('settle r-6, given back').charged, 0);
  assert.equal(at('settle r-6, again'), null);
  assert.deepEqual([at('session_state, nothing running').running, at('session_state, nothing running').reserved], [0, 0]);
});

test('the remote store sends the public key and the token in headers, and {op, args} in the body', async () => {
  const d = await door();
  const store = remoteFor(d);
  await store.accountById('test-acct-headers');
  const seen = d.seen.at(-1);
  assert.equal(seen.path, '/rest/v1/rpc/flowship_rpc');
  assert.equal(seen.apikey, DOOR_KEY);
  assert.equal(seen.token, DOOR_TOKEN);
  assert.deepEqual(JSON.parse(seen.body), { op: 'account_by_id', args: { id: 'test-acct-headers' } });
  // A wrong token is refused by the door: a plain StorageError.
  const wrong = remoteStore({ url: d.url, key: d.key, token: 'x'.repeat(40) });
  await assert.rejects(() => wrong.ping(), (e) => e instanceof StorageError && e.status === 403 && e.op === 'ping');
});

test('a read is tried once more after a failure; a write never', async () => {
  const d = await door();
  const lines = [];
  const store = remoteFor(d);
  d.failNext.account_by_id = 503;
  assert.equal(await store.accountById('test-none'), null, 'the second try answered');
  assert.deepEqual(d.calls.filter((c) => c === 'account_by_id').length, 2);
  for (const [method, args] of [
    ['insertAccount', ['test-acct-w', 'test-subject-w', T0]],
    ['takeState', ['test-state']],
    ['recordEvent', ['test-evt', 'x', T0]],
    ['reserve', [{ accountId: 'test-acct-w', id: 'test-r', amount: 0.1, now: T0, capacity: 1, refillPerMs: 1e-8 }]],
    ['settle', [{ accountId: 'test-acct-w', id: 'test-r', actual: 0.1, now: T0, capacity: 1, refillPerMs: 1e-8 }]],
    ['rateHit', ['test-key', 1, 1000, T0]],
    ['leaseTake', ['test-lease', 'h', 1000, T0]],
  ]) {
    const op = OPS[method].op;
    const before = d.calls.filter((c) => c === op).length;
    d.failNext[op] = 503;
    await assert.rejects(
      () => store[method](...args),
      (e) => {
        lines.push(e.message);
        return e instanceof StorageError && e.status === 503 && e.op === op;
      },
      method,
    );
    assert.equal(d.calls.filter((c) => c === op).length, before + 1, `${method}: one try only`);
  }
  // What a failure says: the op and the status, never the arguments or the token.
  assert.equal(lines.length, 7);
  for (const line of lines) {
    assert.match(line, /^storage [a-z_]+ failed \(503, XX000\)$/);
    assert.ok(!line.includes('test-') && !line.includes(DOOR_TOKEN) && !line.includes(DOOR_KEY), line);
  }
});

test('every call has 5 seconds; a read that times out is tried once more, then fails plainly', async () => {
  assert.equal(STORAGE_TIMEOUT_MS, 5000);
  const d = await door();
  d.hold = 300;
  const store = remoteFor(d, { timeoutMs: 100 });
  await assert.rejects(() => store.accountById('test-slow'), (e) => e instanceof StorageError && e.status === 0 && e.op === 'account_by_id');
  await assert.rejects(() => store.insertSession('test-s', 'test-a', 'app', T0, T0 + 1), (e) => e instanceof StorageError && e.status === 0);
  d.hold = 0;
});

test('a unique value that exists already is a conflict, in both stores', async () => {
  const d = await door();
  for (const store of [sqliteStore(openDb(':memory:')), remoteFor(d)]) {
    await store.insertAccount('test-acct-c1', 'test-subject-c', T0);
    await assert.rejects(() => store.insertAccount('test-acct-c2', 'test-subject-c', T0), StorageConflict);
  }
});

test('a reservation left longer than any request may run is charged at the next reserve', () => {
  assert.ok(STALE_RESERVATION_MS > REQUEST_LIMIT_MS, `${STALE_RESERVATION_MS} > ${REQUEST_LIMIT_MS}`);
  assert.equal(STALE_RESERVATION_MS, 20 * 60_000);
});

test('a failed storage call answers 503 with a plain sentence; the log names the op and the status only', async () => {
  const env = await startAll({}, { storage: 'remote' });
  try {
    const { token } = await appSignIn(env, { sub: 'storage-down' });
    // The session read fails on both tries.
    env.door.down.add('session_state');
    const res = await fetch(`${env.url}/account`, { headers: authed(token) });
    env.door.down.delete('session_state');
    assert.equal(res.status, 503);
    assert.deepEqual(await res.json(), { error: { type: 'storage_unavailable', code: 'storage_unavailable', message: 'The service could not reach its storage. Try again in a moment.' } });
    const line = env.logs.find((l) => l.startsWith('storage session_state failed'));
    assert.equal(line, 'storage session_state failed on GET /account: 503');
    assert.ok(env.logs.every((l) => !l.includes(token) && !l.includes(DOOR_TOKEN)), 'no token in the log');
  } finally {
    await env.close();
  }
});
