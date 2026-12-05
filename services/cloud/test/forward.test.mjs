// scripts/forward-events.mjs, the local stand-in for `stripe listen`, against
// the Stripe stand-in: each new event is delivered once and in the order made,
// however many arrive in a round, also when Stripe lists one late with an
// earlier time or several share a second; a failed
// delivery is tried again and never skipped, a live key is refused before
// anything is sent, and nothing goes anywhere but the local service.
//   node --test services/cloud/test/forward.test.mjs

import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { once } from 'node:events';
import { spawnSync } from 'node:child_process';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { startAll, appSignIn, WEBHOOK_SECRET, NO_NETWORK } from './fakes.mjs';
import { OVERLAP_SECONDS, createForwarder, localTarget } from '../scripts/forward-events.mjs';
import { stripeClient, verifyWebhook } from '../src/stripe.mjs';
import { STRIPE_API_VERSION } from '../src/config.mjs';

const here = dirname(fileURLToPath(import.meta.url));
let env;
before(async () => {
  env = await startAll();
});
after(async () => env.close());

/** A local receiver that records what arrives; `failFor` ids answer 500 once each; `redirectTo` answers 307 there. */
async function receiver() {
  const r = { got: [], failFor: new Set(), tries: new Map(), redirectTo: null };
  const server = createServer(async (req, res) => {
    const chunks = [];
    for await (const c of req) chunks.push(c);
    const raw = Buffer.concat(chunks).toString('utf8');
    const e = verifyWebhook(raw, req.headers['stripe-signature'], [WEBHOOK_SECRET], { now: env.clock.now() });
    r.tries.set(e.id, (r.tries.get(e.id) ?? 0) + 1);
    if (r.redirectTo) {
      res.writeHead(307, { location: r.redirectTo });
      return res.end();
    }
    if (r.failFor.has(e.id)) {
      r.failFor.delete(e.id);
      res.writeHead(500);
      return res.end();
    }
    r.got.push(e.id);
    res.writeHead(200);
    res.end('{}');
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  r.url = `http://127.0.0.1:${server.address().port}/stripe/webhook`;
  r.close = () => new Promise((done) => server.close(done));
  return r;
}

const stripe = () => stripeClient({ secretKey: env.stripe.secretKey, apiBase: env.stripe.url, version: STRIPE_API_VERSION });
const forwarder = (target) => createForwarder({ secretKey: env.stripe.secretKey, webhookSecret: WEBHOOK_SECRET, target, stripe: stripe(), now: env.clock.now });
/** Moves the clock past the start window, so the events of earlier tests are older than any new forwarder reads. */
const quiet = () => env.clock.advance((OVERLAP_SECONDS + 60) * 1000);

test('each new event is delivered once and in order; at the start, the last five minutes are delivered and older events are not', async () => {
  const r = await receiver();
  try {
    quiet();
    const old = env.stripe.event('invoice.paid', { id: 'in_old', subscription: null });
    env.clock.advance((OVERLAP_SECONDS + 1) * 1000);
    // Made while the forwarder was stopped, less than five minutes before it starts again.
    const recent = env.stripe.event('invoice.paid', { id: 'in_recent', subscription: null });
    env.clock.advance(60_000);
    const f = forwarder(r.url);
    await f.start();
    const events = [env.stripe.event('customer.subscription.created', { id: 'sub_a' }), env.stripe.event('invoice.paid', { id: 'in_a' }), env.stripe.event('customer.subscription.updated', { id: 'sub_a' })];
    env.clock.advance(1500);
    const later = env.stripe.event('customer.subscription.deleted', { id: 'sub_a' });
    await f.poll();
    await f.poll();
    await f.poll();
    assert.deepEqual(r.got, [recent, ...events, later].map((e) => e.id), 'in order, each once, the recent one first');
    assert.ok(!r.got.includes(old.id), 'nothing older than five minutes at the start is replayed');
    assert.ok([...r.tries.values()].every((n) => n === 1));
    // An event type the service does not handle is not asked for.
    env.stripe.event('customer.created', { id: 'cus_x' });
    await f.poll();
    assert.equal(r.got.length, 5);
  } finally {
    await r.close();
  }
});

test('a delivery that fails is tried again on the next round, and nothing after it is delivered first', async () => {
  const r = await receiver();
  try {
    quiet();
    const f = forwarder(r.url);
    await f.start();
    const [a, b, c] = [env.stripe.event('invoice.paid', { id: 'in_1' }), env.stripe.event('invoice.paid', { id: 'in_2' }), env.stripe.event('invoice.paid', { id: 'in_3' })];
    r.failFor.add(b.id);
    await f.poll();
    assert.deepEqual(r.got, [a.id], 'it stops at the failure');
    await f.poll();
    assert.deepEqual(r.got, [a.id, b.id, c.id], 'the failed one comes next, then the rest');
    assert.equal(r.tries.get(b.id), 2);
    assert.equal(f.delivered(), 3);
  } finally {
    await r.close();
  }
});

test('an event Stripe lists late, with an earlier time than one already delivered, is still delivered, once', async () => {
  const r = await receiver();
  try {
    quiet();
    const f = forwarder(r.url);
    await f.start();
    env.clock.advance(5000);
    const first = env.stripe.event('customer.subscription.updated', { id: 'sub_late' });
    await f.poll();
    assert.deepEqual(r.got, [first.id]);
    // Stripe lists this one only now, though it was made 3 seconds before the one delivered.
    const late = env.stripe.event('invoice.paid', { id: 'in_late', subscription: 'sub_late' });
    late.created = first.created - 3;
    await f.poll();
    await f.poll();
    assert.deepEqual(r.got, [first.id, late.id], 'the late event is delivered, and nothing twice');
    assert.ok([...r.tries.values()].every((n) => n === 1));
    // Within the overlap the forwarder still reads back; it never delivers anything twice.
    env.clock.advance(60_000);
    const next = env.stripe.event('customer.subscription.updated', { id: 'sub_late' });
    await f.poll();
    assert.deepEqual(r.got, [first.id, late.id, next.id]);
    assert.equal(f.delivered(), 3);
  } finally {
    await r.close();
  }
});

test('events made in the same second are each delivered once, in the order they were made', async () => {
  const r = await receiver();
  try {
    quiet();
    const f = forwarder(r.url);
    await f.start();
    env.clock.advance(2000);
    const a = env.stripe.event('customer.subscription.created', { id: 'sub_same' });
    await f.poll();
    // The same second as the one just delivered, in a later round.
    const b = env.stripe.event('customer.subscription.updated', { id: 'sub_same' });
    // Two more in that second, read in one round: Stripe lists them newest first.
    const c = env.stripe.event('invoice.paid', { id: 'in_same', subscription: 'sub_same' });
    const d = env.stripe.event('customer.subscription.updated', { id: 'sub_same' });
    assert.ok([b, c, d].every((e) => e.created === a.created), 'all four in one second');
    await f.poll();
    await f.poll();
    assert.deepEqual(r.got, [a.id, b.id, c.id, d.id]);
    assert.ok([...r.tries.values()].every((n) => n === 1));
  } finally {
    await r.close();
  }
});

test('more than 2,000 new events in one round: every one is delivered, oldest first', async () => {
  const r = await receiver();
  try {
    quiet();
    const f = forwarder(r.url);
    await f.start();
    env.clock.advance(1000);
    const made = [];
    for (let i = 0; i < 2050; i++) {
      made.push(env.stripe.event('invoice.paid', { id: `in_many_${i}` }));
      if (i % 700 === 699) env.clock.advance(1000);
    }
    await f.poll();
    assert.equal(r.got.length, 2050, 'none is skipped, however many pages there are');
    assert.deepEqual(r.got, made.map((e) => e.id), 'oldest first');
    await f.poll();
    assert.equal(r.got.length, 2050, 'and none twice');
  } finally {
    await r.close();
  }
});

test('a live key is refused before anything is sent', () => {
  const before = env.stripe.requests.length;
  assert.throws(() => createForwarder({ secretKey: 'sk_live_abcdefghijklmnop', webhookSecret: 'whsec_x', target: 'http://127.0.0.1:8787/stripe/webhook', stripe: stripe() }), /live key/);
  assert.throws(() => createForwarder({ secretKey: 'rk_live_abcdefghijklmnop', webhookSecret: 'whsec_x', target: 'http://127.0.0.1:8787/stripe/webhook', stripe: stripe() }), /live key/);
  assert.equal(env.stripe.requests.length, before, 'no request was made');
  const run = spawnSync(process.execPath, ['--import', NO_NETWORK, join(here, '..', 'scripts', 'forward-events.mjs')], { env: { PATH: process.env.PATH, STRIPE_SECRET_KEY: 'sk_live_abcdefghijklmnop', STRIPE_WEBHOOK_SECRET: 'whsec_x' }, encoding: 'utf8', timeout: 20_000 });
  assert.equal(run.status, 1);
  assert.match(run.stderr, /^Refused: STRIPE_SECRET_KEY is a live key/);
  assert.ok(!run.stderr.includes('abcdefghijklmnop'), 'the key is never printed');
});

test('without a webhook secret it stops with one plain sentence', () => {
  const run = spawnSync(process.execPath, ['--import', NO_NETWORK, join(here, '..', 'scripts', 'forward-events.mjs')], { env: { PATH: process.env.PATH, STRIPE_SECRET_KEY: 'sk_test_abcdefghijklmnop' }, encoding: 'utf8', timeout: 20_000 });
  assert.equal(run.status, 2);
  assert.equal(run.stderr.trim().split('\n').length, 1);
  assert.match(run.stderr, /^STRIPE_WEBHOOK_SECRET is not set: add a line STRIPE_WEBHOOK_SECRET=whsec_local_/);
});

test('nothing is delivered anywhere but the local service', () => {
  for (const bad of ['https://evil.example/stripe/webhook', 'http://10.0.0.5:8787/stripe/webhook', 'http://localhost.evil.example:8787/x', 'https://127.0.0.1:8787/stripe/webhook', 'http://user@127.0.0.1:8787/x']) {
    assert.throws(() => localTarget(bad), /Refused/, bad);
    assert.throws(() => createForwarder({ secretKey: env.stripe.secretKey, webhookSecret: 'whsec_x', target: bad, stripe: stripe() }), /Refused/, bad);
  }
  assert.equal(localTarget('http://127.0.0.1:8787/stripe/webhook'), 'http://127.0.0.1:8787/stripe/webhook');
  assert.equal(localTarget('http://localhost:8787/stripe/webhook'), 'http://localhost:8787/stripe/webhook');
});

test('a redirect from the local address is never followed: the delivery counts as failed and is tried again', async () => {
  const r = await receiver();
  const elsewhere = await receiver();
  try {
    quiet();
    const f = forwarder(r.url);
    await f.start();
    const e = env.stripe.event('invoice.paid', { id: 'in_redirected' });
    r.redirectTo = elsewhere.url;
    await f.poll();
    assert.equal(r.tries.get(e.id), 1, 'the local address was asked');
    assert.equal(elsewhere.tries.size, 0, 'nothing was sent where the redirect pointed');
    assert.equal(f.delivered(), 0, 'a redirect is a failed delivery');
    r.redirectTo = null;
    await f.poll();
    assert.deepEqual(r.got, [e.id], 'tried again next round');
    assert.equal(elsewhere.tries.size, 0);
  } finally {
    await r.close();
    await elsewhere.close();
  }
});

test('test mode only: STRIPE_LIVE=yes is refused before anything is sent', () => {
  const before = env.stripe.requests.length;
  assert.throws(() => createForwarder({ secretKey: env.stripe.secretKey, webhookSecret: WEBHOOK_SECRET, live: 'yes', target: 'http://127.0.0.1:8787/stripe/webhook', stripe: stripe() }), /STRIPE_LIVE=yes is set/);
  assert.equal(env.stripe.requests.length, before);
  // NO_NETWORK: even if the refusal broke, the script could not reach Stripe.
  const run = spawnSync(process.execPath, ['--import', NO_NETWORK, join(here, '..', 'scripts', 'forward-events.mjs')], { env: { PATH: process.env.PATH, STRIPE_SECRET_KEY: 'sk_test_abcdefghijklmnop', STRIPE_WEBHOOK_SECRET: 'whsec_local_abc', STRIPE_LIVE: 'yes' }, encoding: 'utf8', timeout: 20_000 });
  assert.equal(run.status, 1);
  assert.match(run.stderr, /^Refused: STRIPE_LIVE=yes is set/);
});

test('forwarded to the real service, a purchase turns Premium on', async () => {
  quiet();
  const f = forwarder(`${env.url}/stripe/webhook`);
  await f.start();
  const { token } = await appSignIn(env, { sub: 'forwarded-buyer' });
  const res = await fetch(`${env.url}/billing/checkout`, { method: 'POST', headers: { authorization: `Bearer ${token}` } });
  const { url } = await res.json();
  env.stripe.completeCheckout(url.split('/').pop());
  await f.poll();
  const account = await (await fetch(`${env.url}/account`, { headers: { authorization: `Bearer ${token}` } })).json();
  assert.equal(account.plan, 'premium');
});
