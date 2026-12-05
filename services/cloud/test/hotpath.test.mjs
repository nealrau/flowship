// Check 8.15, what the service asks of its storage, counted at the local
// stand-in of the database's door: one model request is three storage calls
// (the session with its pacing state, reserve, settle with the usage); purge
// runs at most once per 10 minutes per instance, after a response; rate limit
// keys are keyed hashes (no address is ever stored); two instances start one
// purchase at a time (the billing lease); a reservation a stopped instance left
// is charged in full at that account's next reserve. Nothing reaches the network.
//   node --test services/cloud/test/hotpath.test.mjs

import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { createHash, createHmac, randomUUID } from 'node:crypto';
import { startAll, premiumAccount, appSignIn, authed, deliver } from './fakes.mjs';
import { createService, PURGE_EVERY_MS, STALE_RESERVATION_MS } from '../src/app.mjs';
import { remoteStore } from '../src/db-remote.mjs';
import { levelAt } from '../src/bucket.mjs';

let env;
before(async () => {
  env = await startAll({}, { storage: 'remote' });
});
after(async () => env.close());

const accountOf = (token) => env.db.raw.prepare('SELECT account_id FROM sessions WHERE token_hash = ?').get(createHash('sha256').update(token).digest('hex')).account_id;
const chat = (token, body) => fetch(`${env.url}/v1/chat/completions`, { method: 'POST', headers: authed(token), body: JSON.stringify(body) });
/** Waits (real time, at most 3 s) until `op` shows up at the door after `from`. */
async function until(op, from) {
  const deadline = Date.now() + 3000;
  while (!env.door.calls.slice(from).includes(op)) {
    if (Date.now() > deadline) throw new Error(`no ${op} call`);
    await new Promise((r) => setTimeout(r, 5));
  }
  await new Promise((r) => setTimeout(r, 30));
}

test('one model request is three storage calls: the session with its pacing state, reserve, settle', async () => {
  const token = await premiumAccount(env, 'hot-path');
  for (const body of [
    { model: 'flow-clipper', messages: [{ role: 'user', content: 'Open the notes app.' }] },
    { model: 'flow-flagship', stream: true, messages: [{ role: 'user', content: 'Plan the week.' }] },
  ]) {
    const from = env.door.calls.length;
    const res = await chat(token, body);
    assert.equal(res.status, 200);
    await res.arrayBuffer();
    await until('settle', from);
    const calls = env.door.calls.slice(from).filter((op) => op !== 'purge');
    assert.deepEqual(calls, ['session_state', 'reserve', 'settle'], `${body.model}: ${calls.length} storage calls`);
    assert.ok(calls.length < 4);
  }
});

test('the request is charged before its reply ends (Vercel may stop a function once it has answered): plain, streamed, and a provider error', async () => {
  const token = await premiumAccount(env, 'settle-first');
  for (const [name, body, status] of [
    ['plain', { model: 'flow-clipper', messages: [{ role: 'user', content: 'Hi' }] }, 200],
    ['streamed', { model: 'flow-clipper', stream: true, messages: [{ role: 'user', content: 'Hi' }] }, 200],
    ['provider error', { model: 'flow-clipper', messages: [{ role: 'user', content: 'Hi' }] }, 502],
  ]) {
    if (name === 'provider error') env.upstream.status = 500;
    let open;
    env.door.gates.set('settle', new Promise((r) => (open = r)));
    let ended = false;
    const from = env.door.calls.length;
    const done = chat(token, body).then(async (res) => {
      const text = await res.text();
      ended = true;
      return { status: res.status, text };
    });
    try {
      // The settle step has reached the store and is held there: the reply has not ended.
      const deadline = Date.now() + 3000;
      while (!env.door.calls.slice(from).includes('settle')) {
        if (Date.now() > deadline) throw new Error(`${name}: no settle call`);
        await new Promise((r) => setTimeout(r, 5));
      }
      await new Promise((r) => setTimeout(r, 80));
      assert.equal(ended, false, `${name}: the reply waits for the charge`);
    } finally {
      env.door.gates.delete('settle');
      open();
      env.upstream.status = 200;
    }
    const reply = await done;
    assert.equal(reply.status, status, `${name}: ${reply.text}`);
    assert.equal(ended, true);
  }
});

test('a charge that fails still ends the reply; the reservation is left for the stale rule, with one log line', async () => {
  const token = await premiumAccount(env, 'settle-fails');
  const id = accountOf(token);
  const logged = env.logs.length;
  env.door.down.add('settle');
  try {
    const res = await chat(token, { model: 'flow-clipper', stream: true, messages: [{ role: 'user', content: 'Hi' }] });
    assert.equal(res.status, 200);
    assert.match(await res.text(), /\[DONE\]/, 'the streamed reply is whole');
  } finally {
    env.door.down.delete('settle');
  }
  assert.equal(env.db.reservations().filter((r) => r.account_id === id).length, 1, 'left for the stale rule');
  const lines = env.logs.slice(logged).filter((l) => l.startsWith('settling a request failed'));
  assert.deepEqual(lines, ['settling a request failed: settle 503']);
  for (const r of env.db.reservations().filter((x) => x.account_id === id)) env.db.takeReservation(r.id);
});

test('purge runs at most once per 10 minutes per instance, after a response', async () => {
  const { token } = await appSignIn(env, { sub: 'purge-count' });
  const purges = () => env.door.calls.filter((op) => op === 'purge').length;
  env.clock.advance(PURGE_EVERY_MS);
  const start = purges();
  for (let i = 0; i < 5; i++) await (await fetch(`${env.url}/account`, { headers: authed(token) })).arrayBuffer();
  await new Promise((r) => setTimeout(r, 50));
  assert.equal(purges(), start + 1, 'one purge for five answers');
  env.clock.advance(PURGE_EVERY_MS - 1);
  await (await fetch(`${env.url}/health`)).arrayBuffer();
  await new Promise((r) => setTimeout(r, 50));
  assert.equal(purges(), start + 1, 'not before 10 minutes');
  env.clock.advance(1);
  await (await fetch(`${env.url}/health`)).arrayBuffer();
  await new Promise((r) => setTimeout(r, 50));
  assert.equal(purges(), start + 2);
});

const ADDRESSES = ['127.0.0.1', '::1', '::ffff:127.0.0.1'];
const hmac = (secret, text) => createHmac('sha256', secret).update(text).digest('hex');
/** The rate_hit keys the door saw since `from`. */
const rateKeys = (from = 0) => env.door.seen.slice(from).filter((s) => s.body.includes('"op":"rate_hit"')).map((s) => JSON.parse(s.body).args.key);
/** Another instance of the service on the same door, with its own config; returns its address and a closer. */
async function instance(config) {
  const other = createService({ config, store: remoteStore({ url: env.door.url, key: env.door.key, token: env.door.token }), snapshot: env.snapshot, now: env.clock.now, sleep: env.clock.sleep, stripeApi: env.stripe.url });
  const { createServer } = await import('node:http');
  const { once } = await import('node:events');
  const srv = createServer(other.handler);
  srv.listen(0, '127.0.0.1');
  await once(srv, 'listening');
  return { url: `http://127.0.0.1:${srv.address().port}`, close: () => new Promise((r) => srv.close(r)) };
}
/** One app exchange (refused: no code), which is rate limited first; returns the key the door saw. */
async function exchangeKey(base) {
  const from = env.door.seen.length;
  await (await fetch(`${base}/auth/app/exchange`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: '{}' })).arrayBuffer();
  return rateKeys(from).at(-1);
}

test('rate limit keys are HMAC-SHA256 of the address with the session secret: no address is ever stored', async () => {
  const from = env.door.seen.length;
  await appSignIn(env, { sub: 'rate-keys' });
  const keys = rateKeys(from);
  assert.ok(keys.length >= 2, 'sign-in start and the app exchange are limited');
  const secret = env.config.sessionSecret;
  const expected = new Set(ADDRESSES.flatMap((a) => ['start', 'exchange', 'new-account'].map((kind) => hmac(secret, `${kind}:${a}`))));
  for (const key of keys) assert.ok(expected.has(key), `${key} is the keyed hash of the address`);
  // The same address under another secret gives another key.
  const other = 'another-session-secret-for-tests-00000000';
  const second = await instance({ ...env.config, sessionSecret: other });
  try {
    const mine = await exchangeKey(env.url);
    const theirs = await exchangeKey(second.url);
    assert.ok(ADDRESSES.some((a) => mine === hmac(secret, `exchange:${a}`)));
    assert.ok(ADDRESSES.some((a) => theirs === hmac(other, `exchange:${a}`)));
    assert.notEqual(theirs, mine);
  } finally {
    await second.close();
  }
});

test('without a session secret the rate key is random for the process, never a known constant', async () => {
  const bare = await instance({ ...env.config, sessionSecret: '' });
  try {
    const key = await exchangeKey(bare.url);
    assert.match(key, /^[0-9a-f]{64}$/);
    for (const a of ADDRESSES) {
      for (const known of ['flowship-rate', '']) assert.notEqual(key, hmac(known, `exchange:${a}`), `not keyed with "${known}"`);
      assert.notEqual(key, createHash('sha256').update(`exchange:${a}`).digest('hex'), 'not an unkeyed hash');
    }
    assert.equal(await exchangeKey(bare.url), key, 'the same key for the whole process');
  } finally {
    await bare.close();
  }
});

test('two instances start one purchase at a time: the billing lease', async () => {
  const second = createService({ config: env.config, store: remoteStore({ url: env.door.url, key: env.door.key, token: env.door.token }), snapshot: env.snapshot, now: env.clock.now, sleep: env.clock.sleep, stripeApi: env.stripe.url });
  const { createServer } = await import('node:http');
  const { once } = await import('node:events');
  const srv = createServer(second.handler);
  srv.listen(0, '127.0.0.1');
  await once(srv, 'listening');
  try {
    const { token } = await appSignIn(env, { sub: 'two-instances' });
    const made = () => env.stripe.requests.filter((r) => r.path === '/v1/checkout/sessions' && r.method === 'POST').length;
    const before = made();
    const buy = (base) => fetch(`${base}/billing/checkout`, { method: 'POST', headers: authed(token) }).then(async (r) => ({ status: r.status, body: await r.json() }));
    const [a, b] = await Promise.all([buy(env.url), buy(`http://127.0.0.1:${srv.address().port}`)]);
    assert.equal(a.status, 200, JSON.stringify(a.body));
    assert.equal(b.status, 200, JSON.stringify(b.body));
    assert.equal(a.body.url, b.body.url, 'the second instance found the open checkout');
    assert.equal(made(), before + 1, 'one checkout session');
    assert.ok(env.door.calls.includes('lease_take') && env.door.calls.includes('lease_release'));
  } finally {
    await new Promise((r) => srv.close(r));
  }
});

test('a slot above the account\u2019s limit is given back with a settle of nothing, an op the service\u2019s token may run', async () => {
  const token = await premiumAccount(env, 'slot-back');
  const id = accountOf(token);
  // Two requests of this account already running (on another instance): a third is over the limit.
  const running = [`run-a-${randomUUID()}`, `run-b-${randomUUID()}`];
  for (const r of running) env.db.addReservation(r, id, 0.01, env.clock.now());
  const from = env.door.calls.length;
  const res = await chat(token, { model: 'flow-clipper', messages: [{ role: 'user', content: 'Hi' }] });
  await res.arrayBuffer();
  const calls = env.door.calls.slice(from);
  assert.ok(calls.indexOf('settle') > calls.indexOf('reserve'), calls.join(', '));
  assert.deepEqual(env.door.refused, [], 'take_reservation is never asked for');
  const left = env.db.reservations().filter((r) => r.account_id === id).map((r) => r.id);
  assert.deepEqual(left.sort(), [...running].sort(), 'only the two running ones are left');
  // The request waited (it may be recorded as paced), but giving a slot back charged nothing.
  assert.equal(env.db.usageFor(id).reduce((sum, u) => sum + u.cost_usd, 0), 0);
  for (const r of running) env.db.takeReservation(r);
});

test('a reservation a stopped instance left is charged in full at the account’s next reserve; a running one is not', async () => {
  const token = await premiumAccount(env, 'stale-left');
  const id = accountOf(token);
  const rules = env.service.rules;
  env.db.setBucket(id, 1, env.clock.now());
  env.db.addReservation(`stale-${randomUUID()}`, id, 0.2, env.clock.now() - STALE_RESERVATION_MS - 1000);
  env.db.addReservation(`running-${randomUUID()}`, id, 0.1, env.clock.now() - 60_000);
  const from = env.door.calls.length;
  const res = await chat(token, { model: 'flow-clipper', messages: [{ role: 'user', content: 'Hi' }] });
  assert.equal(res.status, 200, 'not stuck behind what the stopped instance left');
  await res.arrayBuffer();
  await until('settle', from);
  const left = env.db.reservations().filter((r) => r.account_id === id);
  assert.deepEqual(left.map((r) => r.amount), [0.1], 'the running one stays');
  const level = levelAt(rules, env.db.bucket(id), env.clock.now());
  const charged = env.db.usageFor(id).at(-1).cost_usd;
  assert.ok(Math.abs(level - (1 - 0.2 - charged)) < 1e-9, `the stale one was charged: ${level}`);
  for (const r of left) env.db.takeReservation(r.id);
});
