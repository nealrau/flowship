// Check 8.3, fast first (the contract with the app, lead's addition to item 13):
// GET /v1/models lists flow-flagship (the strong tier) and flow-clipper (the
// fast tier); flow-clipper, and any other id, is served by the fast tier;
// flow-flagship by the strong tier when the allowance can pay for it, by the
// fast tier when it cannot; never a stronger tier than asked; the header
// x-flowship-tier says which tier served (also on a pacing answer); pacing only
// when even the fast tier cannot be paid; each step metered at the price of the
// model that served it. Against the stand-ins; nothing reaches a provider.
//   node --test services/cloud/test/tiers.test.mjs

import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { startAll, premiumAccount, authed } from './fakes.mjs';
import { costOf, measure, reservationFor } from '../src/meter.mjs';
import { prepareForward } from '../src/app.mjs';
import { premiumIds } from '../src/models.mjs';

const STRONG = 'anthropic/claude-sonnet-5.5';
const FAST = 'anthropic/claude-haiku-5.5';

let env;
before(async () => {
  env = await startAll({ PREMIUM_PACE_HOLD_MS: '2000' });
});
after(async () => env.close());

const accountOf = (token) => env.db.raw.prepare('SELECT account_id FROM sessions WHERE token_hash = ?').get(createHash('sha256').update(token).digest('hex')).account_id;
const chat = (token, body, signal) => fetch(`${env.url}/v1/chat/completions`, { method: 'POST', headers: authed(token), body: JSON.stringify(body), signal });
const ask = (model, text = 'Open the notes app.') => ({ model, messages: [{ role: 'user', content: text }] });
const reservation = (body, model) => {
  const { forward, maxTokens } = prepareForward(body, env.config.premium);
  return reservationFor(env.snapshot, model, measure(forward, env.config.premium), { ...env.config.premium, maxOutputTokens: maxTokens }).usd;
};
const served = (res) => ({ tier: res.headers.get('x-flowship-tier'), model: res.headers.get('x-flow-model') });

test('GET /v1/models lists the strong tier and the fast tier', async () => {
  const token = await premiumAccount(env, 'tiers-models');
  const list = await (await fetch(`${env.url}/v1/models`, { headers: authed(token) })).json();
  assert.deepEqual(
    list.data.map((m) => m.id),
    ['flow-flagship', 'flow-clipper'],
  );
  // The ids come from brand.json (models.mjs, L42).
  assert.deepEqual(premiumIds(), { strong: 'flow-flagship', fast: 'flow-clipper' });
});

test('flow-clipper, and any other id, is served by the fast tier, even with a full allowance', async () => {
  const token = await premiumAccount(env, 'tiers-fast');
  for (const model of ['flow-clipper', 'gpt-whatever', '', undefined]) {
    const res = await chat(token, ask(model));
    assert.equal(res.status, 200);
    await res.arrayBuffer();
    assert.deepEqual(served(res), { tier: 'fast', model: FAST }, String(model));
  }
});

test('flow-flagship is served by the strong tier when the allowance can pay for it, and the body keeps the provider shape', async () => {
  const token = await premiumAccount(env, 'tiers-strong');
  const res = await chat(token, ask('flow-flagship'));
  assert.equal(res.status, 200);
  assert.deepEqual(served(res), { tier: 'strong', model: STRONG });
  const body = await res.json();
  assert.equal(body.object, 'chat.completion', 'the provider shape, unchanged');
  assert.equal(JSON.parse(env.upstream.received.at(-1).text).model, STRONG);
});

test('flow-flagship is served by the fast tier when the allowance cannot pay for the strong one, and the answer says so', async () => {
  const token = await premiumAccount(env, 'tiers-downgrade');
  const id = accountOf(token);
  const body = ask('flow-flagship');
  const [strong, fast] = [reservation(body, STRONG), reservation(body, FAST)];
  assert.ok(fast < strong);
  env.db.setBucket(id, (strong + fast) / 2, env.clock.now());
  const res = await chat(token, body);
  assert.equal(res.status, 200, 'not paced: the fast tier can be paid');
  await res.arrayBuffer();
  assert.deepEqual(served(res), { tier: 'fast', model: FAST });
  assert.equal(res.headers.get('x-flow-paced'), '0');
});

test('pacing happens only when even the fast tier cannot be paid, and the pacing answer names the tier that would serve', async () => {
  const token = await premiumAccount(env, 'tiers-paced');
  const id = accountOf(token);
  for (const model of ['flow-flagship', 'flow-clipper']) {
    env.db.setBucket(id, 0, env.clock.now());
    const res = await chat(token, ask(model));
    assert.equal(res.status, 429, model);
    assert.equal((await res.json()).error.code, 'flow_pacing');
    assert.equal(res.headers.get('x-flowship-tier'), 'fast', `${model}: from an empty allowance the fast tier would serve`);
  }
  // Slots, not the allowance: with both slots busy and the strong tier payable, the pacing answer says strong.
  env.db.setBucket(id, 1, env.clock.now());
  env.upstream.mode = 'hang';
  const seen = env.upstream.received.length;
  const ac = new AbortController();
  const running = [chat(token, ask('flow-clipper', 'one'), ac.signal).catch(() => null), chat(token, ask('flow-clipper', 'two'), ac.signal).catch(() => null)];
  try {
    await env.upstream.receivedCount(seen + 2);
    const res = await chat(token, ask('flow-flagship'));
    assert.equal(res.status, 429);
    await res.arrayBuffer();
    assert.equal(res.headers.get('x-flowship-tier'), 'strong');
  } finally {
    ac.abort();
    await Promise.all(running);
    env.upstream.mode = 'ok';
    env.upstream.release();
  }
});

test('each step is metered at the price of the model that served it', async () => {
  for (const [model, price] of [
    ['flow-flagship', STRONG],
    ['flow-clipper', FAST],
  ]) {
    const token = await premiumAccount(env, `tiers-meter-${model}`);
    const id = accountOf(token);
    env.upstream.usage = { prompt_tokens: 5000, completion_tokens: 400 };
    const res = await chat(token, ask(model));
    await res.arrayBuffer();
    const row = env.db.usageFor(id).at(-1);
    const expected = costOf(env.snapshot, price, { prompt: 5000, cached: 0, written: 0, completion: 400, reported: null });
    assert.ok(Math.abs(row.cost_usd - expected) < 1e-12, `${model}: charged ${row.cost_usd}, ${price} costs ${expected}`);
  }
  env.upstream.usage = { prompt_tokens: 1200, completion_tokens: 150 };
});
