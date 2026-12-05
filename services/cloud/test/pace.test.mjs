// Check 8.3: Premium usage is never cut off: a cost bucket paces very heavy use
// instead of blocking it, and the worst-case monthly cost stays below the
// bucket bound. Also: the endpoint keeps prompt caching intact and meters
// cached tokens at the cached price.
//   node --test services/cloud/test/pace.test.mjs

import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { Pacer, bucketRules, memoryStore, levelAt } from '../src/bucket.mjs';
import { costOf, loadSnapshot, maxCostFor, measure, overageCeiling, pricesFor, readUsage, reservationFor } from '../src/meter.mjs';
import { calculate } from '../src/pricing.mjs';
import { startAll, premiumAccount, authed } from './fakes.mjs';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

const DAY = 86_400_000;
const snapshot = loadSnapshot(join(dirname(fileURLToPath(import.meta.url)), '..', 'pricing'));

/** A small deterministic random source, so the simulation is the same every run. */
function rng(seed = 42) {
  let s = seed >>> 0;
  return () => {
    s = (s * 1664525 + 1013904223) >>> 0;
    return s / 2 ** 32;
  };
}

test('a user who never stops is paced, never refused, and costs at most burst + refill', () => {
  const rules = bucketRules({ capacityUsd: 1, refillUsdPerMonth: 8, monthDays: 31 });
  let t = 0;
  const pacer = new Pacer(rules, memoryStore(), () => t);
  const random = rng();
  const month = 31 * DAY;
  let asked = 0;
  let served = 0;
  let longestWait = 0;
  let paced = 0;
  while (t < month) {
    const reservation = 0.002 + random() * 0.1; // up to ten cents a request
    asked += 1;
    let r = pacer.reserve('heavy', reservation);
    if (!r.ok) {
      paced += 1;
      assert.ok(Number.isFinite(r.waitMs) && r.waitMs > 0, 'a wait is always finite');
      longestWait = Math.max(longestWait, r.waitMs);
      t += r.waitMs;
      r = pacer.reserve('heavy', reservation);
    }
    assert.ok(r.ok, 'after the wait the request runs');
    served += 1;
    t += 2_000; // the request takes two seconds
    pacer.settle('heavy', r.id, reservation * random()); // the real cost is never above the reservation
  }
  const spent = pacer.spent.get('heavy');
  assert.equal(served, asked, 'every request ran');
  assert.ok(paced > asked / 2, `very heavy use is paced (${paced} of ${asked})`);
  assert.ok(spent <= rules.boundFor(t) + 1e-9, `spent ${spent} within ${rules.boundFor(t)}`);
  assert.ok(spent > rules.monthlyBound * 0.95, 'the heavy user does get the whole allowance');
  assert.ok(longestWait <= 0.102 / rules.refillPerMs + 1, 'the longest wait is one request’s worth of refill');
});

test('the bound holds over any 31-day window, not only from a full start', () => {
  const rules = bucketRules({ capacityUsd: 1, refillUsdPerMonth: 8, monthDays: 31 });
  let t = 0;
  const pacer = new Pacer(rules, memoryStore(), () => t);
  const spends = [];
  const random = rng(7);
  while (t < 93 * DAY) {
    // Quiet for days, then flat out: the pattern that would game a monthly cap.
    if (random() < 0.002) t += 3 * DAY;
    const amount = 0.05;
    let r = pacer.reserve('a', amount);
    if (!r.ok) {
      t += r.waitMs;
      r = pacer.reserve('a', amount);
    }
    pacer.settle('a', r.id, amount);
    spends.push([t, amount]);
    t += 1000;
  }
  const window = 31 * DAY;
  let worst = 0;
  let lo = 0;
  let sum = 0;
  for (let hi = 0; hi < spends.length; hi++) {
    sum += spends[hi][1];
    while (spends[hi][0] - spends[lo][0] > window) sum -= spends[lo++][1];
    worst = Math.max(worst, sum);
  }
  assert.ok(worst <= rules.monthlyBound + 0.05 + 1e-9, `worst 31-day spend ${worst} vs bound ${rules.monthlyBound}`);
});

test('a request larger than the burst is reported, not left waiting forever', () => {
  const rules = bucketRules({ capacityUsd: 1, refillUsdPerMonth: 8 });
  const pacer = new Pacer(rules, memoryStore(), () => 0);
  const r = pacer.reserve('a', 2);
  assert.equal(r.ok, false);
  assert.equal(r.tooLarge, true);
});

test('the levels refill at a steady rate up to the burst', () => {
  const rules = bucketRules({ capacityUsd: 1, refillUsdPerMonth: 8, monthDays: 31 });
  assert.equal(levelAt(rules, null, 0), 1);
  const half = levelAt(rules, { level: 0, at: 0 }, 31 * DAY * (0.5 / 8));
  assert.ok(Math.abs(half - 0.5) < 1e-9);
  assert.equal(levelAt(rules, { level: 0.9, at: 0 }, 31 * DAY), 1);
});

test('metering counts cached input at the cached price and cache writes at the write price', () => {
  const sonnet = pricesFor(snapshot, 'anthropic/claude-sonnet-5.5');
  const counts = { prompt: 10_000, cached: 8_000, written: 1_500, completion: 300, reported: null };
  const expected = 500 * sonnet.input + 8_000 * sonnet.cacheRead + 1_500 * sonnet.cacheWrite + 300 * sonnet.output;
  assert.ok(Math.abs(costOf(snapshot, 'anthropic/claude-sonnet-5.5', counts) - expected) < 1e-12);
  const uncached = costOf(snapshot, 'anthropic/claude-sonnet-5.5', { ...counts, cached: 0, written: 0 });
  assert.ok(costOf(snapshot, 'anthropic/claude-sonnet-5.5', counts) < uncached / 2, 'a well-cached request costs far less');
  // Haiku 5.5 is dearer for prompts over 100,000 tokens: the snapshot knows.
  const long = pricesFor(snapshot, 'anthropic/claude-haiku-5.5', 150_000);
  assert.equal(long.input, 0.5 / 1e6);
  // A provider's own higher figure wins.
  assert.equal(costOf(snapshot, 'anthropic/claude-haiku-5.5', { prompt: 1, cached: 0, written: 0, completion: 1, reported: 1 }), 1);
  assert.deepEqual(readUsage({ prompt_tokens: 10, completion_tokens: 2, prompt_tokens_details: { cached_tokens: 4, cache_write_tokens: 3 } }), { prompt: 10, completion: 2, cached: 4, written: 3, reported: null });
});

// Corrected in the second review: the reservation is now an estimate, so a real
// cost may exceed it. What must hold instead: a request billed as estimated fits
// its reservation, and no request can exceed it by more than the overage ceiling.
test('a request billed as estimated fits its reservation, and none exceeds it by more than the overage ceiling', () => {
  const body = { messages: [{ role: 'system', content: 'x'.repeat(20_000) }, { role: 'user', content: [{ type: 'text', text: 'hello' }, { type: 'image_url', image_url: { url: `data:image/png;base64,${'A'.repeat(400_000)}` } }] }] };
  const size = measure(body, { maxImages: 8 });
  assert.equal(size.images, 1);
  assert.ok(size.textBytes < 25_000, 'image data is not counted as text');
  const limits = { maxOutputTokens: 4096, imageTokenBound: 2500, bytesPerToken: 2.5, outputEstimate: 1024, maxImages: 8 };
  for (const model of ['anthropic/claude-sonnet-5.5', 'anthropic/claude-haiku-5.5']) {
    const r = reservationFor(snapshot, model, size, limits);
    // Billed as estimated: every estimated input token written to the cache, the estimated output.
    const asEstimated = costOf(snapshot, model, { prompt: r.inputTokens, cached: 0, written: r.inputTokens, completion: r.outputTokens, reported: null });
    assert.ok(r.usd >= asEstimated - 1e-12, model);
    // The worst it can be billed (one token per byte, full output) stays within the ceiling.
    const ceiling = overageCeiling(snapshot, model, 30_000, limits);
    assert.ok(maxCostFor(snapshot, model, size, limits) - r.usd <= ceiling + 1e-12, model);
  }
  assert.throws(() => measure({ messages: [{ role: 'user', content: [{ type: 'file', file: {} }] }] }, { maxImages: 8 }), /text and images/);
});

/* ------------------------------------------------------------ over HTTP */

let env;
before(async () => {
  env = await startAll({ PREMIUM_PACE_HOLD_MS: '5000' });
});
after(async () => env.close());

const chat = (token, body) => fetch(`${env.url}/v1/chat/completions`, { method: 'POST', headers: authed(token), body: JSON.stringify(body) });

test('the endpoint forwards the caller’s prefix byte for byte and keeps cache fields both ways', async () => {
  const token = await premiumAccount(env, 'cache-user');
  const messages = [
    { role: 'system', content: [{ type: 'text', text: 'You are Flow. éè Stable rules.', cache_control: { type: 'ephemeral' } }] },
    { role: 'user', content: [{ type: 'text', text: 'Open the notes app.' }] },
  ];
  const tools = [{ type: 'function', function: { name: 'click', parameters: { type: 'object', properties: { x: { type: 'number' } } } } }];
  env.upstream.usage = { prompt_tokens: 4000, completion_tokens: 100, prompt_tokens_details: { cached_tokens: 3500, cache_write_tokens: 0 } };
  const res = await chat(token, { model: 'flow-flagship', messages, tools, cache_control: { type: 'ephemeral' }, max_tokens: 64000 });
  assert.equal(res.status, 200);
  const out = await res.json();
  assert.deepEqual(out.usage.prompt_tokens_details, { cached_tokens: 3500, cache_write_tokens: 0 }, 'cache counts reach the caller');
  const sent = JSON.parse(env.upstream.received.at(-1).text);
  assert.equal(JSON.stringify(sent.messages), JSON.stringify(messages), 'messages are unchanged, byte for byte');
  assert.equal(JSON.stringify(sent.tools), JSON.stringify(tools), 'tools are unchanged');
  assert.deepEqual(sent.cache_control, { type: 'ephemeral' }, 'top-level cache_control passes through');
  assert.deepEqual(Object.keys(sent), ['model', 'messages', 'tools', 'cache_control', 'max_tokens'], 'field order is kept');
  assert.equal(sent.model, 'anthropic/claude-sonnet-5.5', 'a full bucket runs the strongest model');
  assert.equal(sent.max_tokens, 4096, 'the output cap applies');
  assert.equal(env.upstream.received.at(-1).auth, 'Bearer upstream-test-key');
  const row = env.db.usageFor(env.db.raw.prepare('SELECT account_id FROM usage ORDER BY rowid DESC LIMIT 1').get().account_id).at(-1);
  const p = pricesFor(snapshot, 'anthropic/claude-sonnet-5.5');
  assert.ok(Math.abs(row.cost_usd - (500 * p.input + 3500 * p.cacheRead + 100 * p.output)) < 1e-12, 'metered at the cached price');
  assert.equal(row.cached_tokens, 3500);
});

test('streaming passes through and is metered from the final usage chunk', async () => {
  const token = await premiumAccount(env, 'stream-user');
  env.upstream.usage = { prompt_tokens: 2000, completion_tokens: 50 };
  const res = await chat(token, { model: 'x', stream: true, messages: [{ role: 'user', content: 'Hi' }] });
  assert.equal(res.status, 200);
  const text = await res.text();
  assert.match(text, /"usage"/);
  assert.match(text, /\[DONE\]/);
  const sent = JSON.parse(env.upstream.received.at(-1).text);
  assert.deepEqual(sent.stream_options, { include_usage: true });
});

test('very heavy use over HTTP is paced (held, then asked to wait), never cut off, and costs at most the bound', async () => {
  const token = await premiumAccount(env, 'heavy-user');
  // Every request really costs about 4.6 cents on the strong model.
  env.upstream.usage = { prompt_tokens: 20_000, completion_tokens: 600 };
  const big = 'y'.repeat(30_000);
  const start = env.clock.now();
  let ok = 0;
  let held = 0;
  let toldToWait = 0;
  const models = new Set();
  for (let i = 0; i < 400; i++) {
    const res = await chat(token, { model: 'flow-flagship', messages: [{ role: 'user', content: `${big} ${i}` }] });
    if (res.status === 429) {
      toldToWait += 1;
      const body = await res.json();
      assert.equal(body.error.code, 'flow_pacing');
      assert.match(body.error.message, /pacing itself/);
      const after = Number(res.headers.get('retry-after'));
      assert.ok(after > 0 && Number.isFinite(after));
      env.clock.advance(after * 1000); // the app waits as told, then sends again
      const again = await chat(token, { model: 'flow-flagship', messages: [{ role: 'user', content: `${big} ${i}` }] });
      assert.equal(again.status, 200, 'after the wait the same request runs');
      ok += 1;
      models.add(again.headers.get('x-flow-model'));
      continue;
    }
    assert.equal(res.status, 200);
    if (res.headers.get('x-flow-paced') === '1') held += 1;
    models.add(res.headers.get('x-flow-model'));
    ok += 1;
  }
  assert.equal(ok, 400, 'every request was answered');
  assert.ok(held + toldToWait > 0, 'heavy use was paced');
  assert.ok(models.has('anthropic/claude-sonnet-5.5') && models.has('anthropic/claude-haiku-5.5'), 'it moved to the economical model when the bucket ran low');
  const account = env.db.raw.prepare('SELECT account_id, SUM(cost_usd) AS spent FROM usage GROUP BY account_id ORDER BY spent DESC LIMIT 1').get();
  // These requests bill more tokens than estimated, so the bound includes the overages
  // of the requests that can run at once (docs/pricing.md, The bound).
  const { inFlight, largestOverage } = calculate();
  const bound = env.service.rules.boundFor(env.clock.now() - start) + inFlight * largestOverage;
  assert.ok(account.spent <= bound + 1e-9, `spent ${account.spent} within ${bound}`);
});

test('a running task is never cut off by its own size: too large for Premium is a plain 413', async () => {
  const token = await premiumAccount(env, 'huge-user');
  const res = await chat(token, { model: 'x', messages: [{ role: 'user', content: 'z'.repeat(7_000_000) }] });
  assert.equal(res.status, 413);
  assert.equal(
    (await res.json()).error.message,
    'This step is larger than Premium takes at once (200 KB of text and 6 images). Shorten the task, or use your own key for it.',
  );
});
