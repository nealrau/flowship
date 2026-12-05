// Check 8.3, second part: the bound holds against a provider and callers that
// misbehave. Once a request reaches the provider it is charged (its real usage,
// or its whole reservation when the usage never arrives); callers cannot widen
// what a request may cost; a cost above the reservation is recorded and cannot
// push an account further below zero than that overage; a restart charges
// requests that were still running.
//   node --test services/cloud/test/bound.test.mjs

import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { startAll, premiumAccount, authed } from './fakes.mjs';
import { Pacer, bucketRules, levelAt } from '../src/bucket.mjs';
import { openDb, sqliteStore } from '../src/db.mjs';
import { calculate } from '../src/pricing.mjs';
import { measure, reservationFor, pricesFor } from '../src/meter.mjs';
import { prepareForward } from '../src/app.mjs';

// Requests whose cost these tests compute for the strongest model ask for it (flow-flagship, the strong tier);
// a full bucket can pay for it, so the strong tier serves them. Any other id is served by the fast tier.
const STRONG = 'anthropic/claude-sonnet-5.5';
/** The whole answer to a step above the size limit, with the published limit in it (200 KB, 6 images). */
const TOO_LARGE = 'This step is larger than Premium takes at once (200 KB of text and 6 images). Shorten the task, or use your own key for it.';
let env;
before(async () => {
  env = await startAll({ PREMIUM_PACE_HOLD_MS: '5000' });
});
after(async () => env.close());

const accountOf = (e, token) => e.db.raw.prepare('SELECT account_id FROM sessions WHERE token_hash = ?').get(createHash('sha256').update(token).digest('hex')).account_id;
const levelOf = (e, id) => levelAt(e.service.rules, e.db.bucket(id), e.clock.now());
const usageOf = (e, id) => e.db.raw.prepare('SELECT COALESCE(SUM(requests),0) AS requests, COALESCE(SUM(cost_usd),0) AS cost FROM usage WHERE account_id = ?').get(id);
const reservationOf = (e, body, model = STRONG) => {
  const { forward, maxTokens } = prepareForward(body, e.config.premium);
  return reservationFor(e.snapshot, model, measure(forward, e.config.premium), { ...e.config.premium, maxOutputTokens: maxTokens }).usd;
};

/** Polls `check` every 5 ms of real time; fails after `ms`. */
async function waitFor(check, ms = 5000) {
  const deadline = Date.now() + ms;
  while (!check()) {
    if (Date.now() > deadline) throw new Error('timed out waiting');
    await new Promise((r) => setTimeout(r, 5));
  }
}

const send = (e, token, body, signal) => fetch(`${e.url}/v1/chat/completions`, { method: 'POST', headers: authed(token), body: JSON.stringify(body), signal });

test('a client that goes away before the provider answers is charged the whole reservation, and the provider request is stopped', async () => {
  const token = await premiumAccount(env, 'abort-before');
  const id = accountOf(env, token);
  const body = { model: 'flow-flagship', messages: [{ role: 'user', content: 'Plan my week.' }] };
  const reserved = reservationOf(env, body);
  env.upstream.mode = 'hang';
  const seen = env.upstream.received.length;
  const closed = env.upstream.closed;
  const ac = new AbortController();
  const pending = send(env, token, body, ac.signal).catch(() => null);
  try {
    await env.upstream.receivedCount(seen + 1);
    ac.abort();
    await pending;
    await waitFor(() => usageOf(env, id).requests >= 1);
    await waitFor(() => env.upstream.closed > closed);
  } finally {
    env.upstream.mode = 'ok';
    env.upstream.release();
  }
  assert.ok(Math.abs(usageOf(env, id).cost - reserved) < 1e-12, `charged ${usageOf(env, id).cost}, reserved ${reserved}`);
  assert.ok(Math.abs(levelOf(env, id) - (1 - reserved)) < 1e-9, 'the bucket went down by the reservation');
});

test('a client that goes away after the headers is charged the whole reservation, and the provider request is stopped', async () => {
  const token = await premiumAccount(env, 'abort-after');
  const id = accountOf(env, token);
  const body = { model: 'flow-flagship', stream: true, messages: [{ role: 'user', content: 'Write a long letter.' }] };
  const reserved = reservationOf(env, body);
  env.upstream.mode = 'headers';
  const closed = env.upstream.closed;
  const ac = new AbortController();
  try {
    const res = await send(env, token, body, ac.signal);
    assert.equal(res.status, 200);
    const held = env.db.raw.prepare("SELECT COUNT(*) AS n FROM sqlite_master WHERE name = 'reservations'").get().n
      ? env.db.raw.prepare('SELECT COALESCE(SUM(amount),0) AS a FROM reservations WHERE account_id = ?').get(id).a
      : 0;
    assert.ok(Math.abs(held - reserved) < 1e-12, 'while it runs, the reservation is kept in the database');
    ac.abort();
    await waitFor(() => usageOf(env, id).requests >= 1);
    await waitFor(() => env.upstream.closed > closed);
  } finally {
    env.upstream.mode = 'ok';
    env.upstream.release();
  }
  assert.ok(Math.abs(usageOf(env, id).cost - reserved) < 1e-12);
});

test('a provider that fails in the middle of a stream is charged the whole reservation', async () => {
  const token = await premiumAccount(env, 'mid-stream');
  const id = accountOf(env, token);
  const body = { model: 'flow-flagship', stream: true, messages: [{ role: 'user', content: 'Summarize this.' }] };
  const reserved = reservationOf(env, body);
  env.upstream.mode = 'break';
  try {
    const res = await send(env, token, body);
    await res.text().catch(() => '');
    await waitFor(() => usageOf(env, id).requests >= 1);
  } finally {
    env.upstream.mode = 'ok';
  }
  assert.ok(Math.abs(usageOf(env, id).cost - reserved) < 1e-12);
});

test('two overages at once are both charged in full and recorded on their own', async () => {
  const token = await premiumAccount(env, 'over-usage');
  const id = accountOf(env, token);
  const body = { model: 'flow-flagship', messages: [{ role: 'user', content: 'Hello' }] };
  const reserved = reservationOf(env, body);
  env.upstream.usage = { prompt_tokens: 3_000_000, completion_tokens: 0 };
  try {
    // Two at once, both over: neither may wipe out the other's charge.
    const [a, b] = await Promise.all([send(env, token, body), send(env, token, body)]);
    assert.equal(a.status, 200);
    assert.equal(b.status, 200);
  } finally {
    env.upstream.usage = { prompt_tokens: 1200, completion_tokens: 150 };
  }
  const actual = 3_000_000 * pricesFor(env.snapshot, STRONG).input;
  const overage = actual - reserved;
  const row = env.db.raw.prepare('SELECT COALESCE(SUM(overage_usd),0) AS o FROM usage WHERE account_id = ?').get(id);
  assert.ok(Math.abs(row.o - 2 * overage) < 1e-9, `overage recorded: ${row.o}`);
  assert.ok(Math.abs(levelOf(env, id) - (1 - 2 * actual)) < 1e-9, `level ${levelOf(env, id)}: both requests were charged in full (${1 - 2 * actual})`);
  // The owner's figure: scripts/usage-report.mjs prints db.totals().
  assert.ok(env.db.totals().overageUsd >= 2 * overage - 1e-9, 'the owner can see the total overage');
});

test('callers cannot widen a request: output caps, answer count, model lists and paid extras are not forwarded', async () => {
  const token = await premiumAccount(env, 'fields');
  const messages = [{ role: 'system', content: [{ type: 'text', text: 'Stable rules.', cache_control: { type: 'ephemeral' } }] }, { role: 'user', content: 'Hi' }];
  const tools = [{ type: 'function', function: { name: 'click', parameters: { type: 'object', properties: {} } } }];
  const res = await send(env, token, {
    model: 'flow-flagship',
    messages,
    tools,
    tool_choice: 'auto',
    max_completion_tokens: 1,
    max_tokens: 64000,
    n: 5,
    models: ['openai/gpt-6-astra-pro'],
    route: 'fallback',
    plugins: [{ id: 'web', max_results: 50 }],
    web_search_options: { search_context_size: 'high' },
    reasoning: { max_tokens: 100000 },
    provider: { order: ['azure'], allow_fallbacks: true },
    prediction: { type: 'content', content: 'x'.repeat(10) },
    service_tier: 'priority',
    modalities: ['text', 'audio'],
    audio: { voice: 'alloy', format: 'wav' },
    transforms: ['middle-out'],
    user: 'someone@example.com',
    cache_control: { type: 'ephemeral' },
  });
  assert.equal(res.status, 200);
  const raw = env.upstream.received.at(-1).text;
  const sent = JSON.parse(raw);
  for (const k of ['n', 'models', 'route', 'plugins', 'web_search_options', 'reasoning', 'provider', 'prediction', 'service_tier', 'modalities', 'audio', 'transforms', 'user']) assert.ok(!(k in sent), `${k} is not forwarded`);
  assert.equal(sent.model, STRONG);
  for (const k of ['max_tokens', 'max_completion_tokens']) if (k in sent) assert.ok(sent[k] <= env.config.premium.maxOutputTokens, `${k} is capped`);
  assert.ok('max_tokens' in sent, 'the cap the provider honors is always set');
  assert.equal(JSON.stringify(sent.messages), JSON.stringify(messages), 'messages stay byte for byte');
  assert.equal(JSON.stringify(sent.tools), JSON.stringify(tools), 'tools stay byte for byte');
  assert.equal(sent.tool_choice, 'auto');
  assert.deepEqual(sent.cache_control, { type: 'ephemeral' });
  assert.ok(raw.indexOf('"messages"') < raw.indexOf('"tools"'), 'the order of the cached fields is kept');
});

test('a message disguised as an image is counted in full', async () => {
  const token = await premiumAccount(env, 'disguised');
  const size = measure({ messages: [{ role: 'user', type: 'image', content: 'z'.repeat(3_000_000) }] }, env.config.premium);
  assert.ok(size.textBytes >= 3_000_000, `measured ${size.textBytes} bytes`);
  assert.equal(size.images, 0);
  const odd = measure({ messages: [{ role: 'user', content: [{ type: 'image_url', image_url: { url: 'https://x.example/a.png' }, text: 'y'.repeat(100_000) }] }] }, env.config.premium);
  assert.ok(odd.textBytes >= 100_000, 'an image part with extra fields is counted in full');
  const res = await send(env, token, { model: 'x', messages: [{ role: 'user', type: 'image', content: 'z'.repeat(3_000_000) }] });
  assert.equal(res.status, 413, 'three megabytes of text are too large for one Premium request');
});

test('many requests at once never spend more than the bucket holds', async () => {
  const token = await premiumAccount(env, 'racing');
  const id = accountOf(env, token);
  const start = env.clock.now();
  // Each really costs its whole reservation (the worst case without an overage).
  const body = { model: 'flow-flagship', messages: [{ role: 'user', content: 'q'.repeat(40_000) }] };
  const { forward, maxTokens } = prepareForward(body, env.config.premium);
  const est = reservationFor(env.snapshot, STRONG, measure(forward, env.config.premium), { ...env.config.premium, maxOutputTokens: maxTokens });
  env.upstream.usage = { prompt_tokens: est.inputTokens, completion_tokens: est.outputTokens, prompt_tokens_details: { cached_tokens: 0, cache_write_tokens: est.inputTokens } };
  try {
    const results = await Promise.all(Array.from({ length: 40 }, () => send(env, token, body).then((r) => r.status)));
    assert.ok(results.every((s) => s === 200 || s === 429), `statuses ${[...new Set(results)]}`);
  } finally {
    env.upstream.usage = { prompt_tokens: 1200, completion_tokens: 150 };
  }
  const spent = usageOf(env, id).cost;
  assert.ok(spent <= env.service.rules.boundFor(env.clock.now() - start) + 1e-9, `spent ${spent}`);
  assert.ok(levelOf(env, id) >= -1e-9, 'the level never went below zero');
});

test('a restart charges the requests that were still running, once', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'flowship-cloud-'));
  const e = await startAll({ PREMIUM_PACE_HOLD_MS: '5000' }, { dbPath: join(dir, 'cloud.sqlite') });
  try {
    const token = await premiumAccount(e, 'restart');
    const id = accountOf(e, token);
    const body = { model: 'flow-flagship', messages: [{ role: 'user', content: 'Long task.' }] };
    const reserved = reservationOf(e, body);
    e.upstream.mode = 'hang';
    const ac = new AbortController();
    const pending = send(e, token, body, ac.signal).catch(() => null);
    await e.upstream.receivedCount(e.upstream.received.length || 1);
    // The service stops here without settling; a new copy starts on the same database.
    e.restart();
    assert.ok(Math.abs(levelOf(e, id) - (1 - reserved)) < 1e-9, `after the restart the level is ${levelOf(e, id)}`);
    // The old copy finishing later does not charge it a second time.
    ac.abort();
    await pending;
    e.upstream.release();
    await new Promise((r) => setTimeout(r, 100));
    assert.ok(Math.abs(levelOf(e, id) - (1 - reserved)) < 1e-9, 'charged once');
  } finally {
    await e.close();
    rmSync(dir, { recursive: true, force: true });
  }
});

test('the reservation rests on an estimate of tokens, each request has a size limit, and waits stay within what the copy states', async () => {
  const token = await premiumAccount(env, 'sizes');
  const id = accountOf(env, token);
  // Over the size limit: refused before it can cost anything.
  const huge = await send(env, token, { model: 'x', messages: [{ role: 'user', content: 'w'.repeat(env.config.premium.maxTextBytes + 1000) }] });
  assert.equal(huge.status, 413);
  assert.equal((await huge.json()).error.message, TOO_LARGE);
  // Above the strongest model's limit: the fast model takes it.
  const mid = await send(env, token, { model: 'flow-flagship', messages: [{ role: 'user', content: 'm'.repeat(env.config.premium.strongMaxTextBytes + 1000) }] });
  assert.equal(mid.status, 200);
  assert.equal(mid.headers.get('x-flow-model'), 'anthropic/claude-haiku-5.5');
  // From an empty bucket, a request near the size limit is asked to wait no longer than the copy says.
  env.db.setBucket(id, 0, env.clock.now());
  const big = await send(env, token, { model: 'x', messages: [{ role: 'user', content: 'b'.repeat(env.config.premium.maxTextBytes - 2000) }] });
  assert.equal(big.status, 429);
  const { copy } = calculate();
  const seconds = Number(big.headers.get('retry-after'));
  assert.ok(seconds <= Number(copy.waitFirst) * 60, `told to wait ${seconds} s; the copy says up to about ${copy.waitFirst} minutes`);
});

test('server-side tools are refused; function tools pass', async () => {
  const token = await premiumAccount(env, 'tools');
  for (const tools of [[{ type: 'web_search_preview' }], [{ type: 'code_interpreter' }], [{ type: 'function', function: { name: 'f', parameters: {} } }, { type: 'web_search' }], 'web']) {
    const res = await send(env, token, { model: 'x', messages: [{ role: 'user', content: 'Hi' }], tools });
    assert.equal(res.status, 400, JSON.stringify(tools));
  }
  const ok = await send(env, token, { model: 'x', messages: [{ role: 'user', content: 'Hi' }], tools: [{ type: 'function', function: { name: 'f', parameters: {} } }] });
  assert.equal(ok.status, 200);
});

test('a provider timeout (408, 499) costs the reservation; refusals (400, 401, 402, 403, 429) cost nothing', async () => {
  const token = await premiumAccount(env, 'refusals');
  const id = accountOf(env, token);
  const body = { model: 'flow-flagship', messages: [{ role: 'user', content: 'Hi' }] };
  const reserved = reservationOf(env, body);
  try {
    for (const [status, expected] of [[408, reserved], [499, reserved], [400, 0], [401, 0], [402, 0], [403, 0], [429, 0]]) {
      const { cost: before, requests } = usageOf(env, id);
      env.upstream.status = status;
      const res = await send(env, token, body);
      assert.equal(res.status, 502);
      await waitFor(() => usageOf(env, id).requests > requests);
      assert.ok(Math.abs(usageOf(env, id).cost - before - expected) < 1e-12, `${status}: charged ${usageOf(env, id).cost - before}, expected ${expected}`);
    }
  } finally {
    env.upstream.status = 200;
  }
});

test('a crash between removing a reservation and charging it loses nothing', async () => {
  const db = openDb(':memory:');
  let t = 1_000_000;
  let failNext = false;
  const store = {
    get: (a) => db.bucket(a),
    set: (a, level, at) => {
      if (failNext) {
        failNext = false;
        throw new Error('the service stopped here');
      }
      db.setBucket(a, level, at);
    },
    addReservation: db.addReservation,
    takeReservation: db.takeReservation,
    reservedFor: db.reservedFor,
    runningFor: db.runningFor,
    reservations: db.reservations,
    transaction: db.transaction,
  };
  const pacer = new Pacer(bucketRules({ capacityUsd: 1, refillUsdPerMonth: 7.75 }), store, () => t);
  const r = pacer.reserve('acct', 0.25);
  failNext = true;
  assert.throws(() => pacer.settle('acct', r.id, 0.2), /stopped here/);
  assert.equal(db.reservedFor('acct'), 0.25, 'the reservation is still there');
  // The next start charges it in full: the service's start step (recoverAll), as it runs on the SQLite file.
  assert.equal(await sqliteStore(db).recoverAll({ now: t, capacity: pacer.rules.capacity, refillPerMs: pacer.rules.refillPerMs }), 1);
  assert.ok(Math.abs(levelAt(pacer.rules, db.bucket('acct'), t) - 0.75) < 1e-12);
  db.close();
});

/**
 * The largest request the service accepts: text up to the limit, every image it
 * takes, and cache writes at the 1-hour price. Built from the measured size, so
 * it lands just under the text limit whatever the JSON around it adds.
 */
function worstAccepted(e) {
  const images = Array.from({ length: e.config.premium.maxImages }, () => ({ type: 'image_url', image_url: { url: 'data:image/png;base64,AAAA' } }));
  const shape = (n) => ({ model: 'x', messages: [{ role: 'system', content: [{ type: 'text', text: 'r', cache_control: { type: 'ephemeral', ttl: '1h' } }] }, { role: 'user', content: [{ type: 'text', text: 'w'.repeat(n) }, ...images] }] });
  const overhead = measure(prepareForward(shape(0), e.config.premium).forward, e.config.premium).textBytes;
  const body = shape(e.config.premium.maxTextBytes - overhead);
  const size = measure(prepareForward(body, e.config.premium).forward, e.config.premium);
  assert.equal(size.textBytes, e.config.premium.maxTextBytes, 'exactly at the text limit');
  assert.equal(size.images, e.config.premium.maxImages);
  assert.equal(size.oneHourCache, true);
  return body;
}

test('the worst accepted request waits no longer than the published ceiling, from an empty bucket and after the largest overages', async () => {
  const token = await premiumAccount(env, 'worst-wait');
  const id = accountOf(env, token);
  const r = calculate();
  const body = worstAccepted(env);
  // From an empty bucket: the published "first step after it runs out" ceiling.
  env.db.setBucket(id, 0, env.clock.now());
  const empty = await send(env, token, body);
  assert.equal(empty.status, 429);
  const wait = Number(empty.headers.get('retry-after'));
  assert.ok(wait <= Number(r.copy.waitFirst) * 60, `told to wait ${wait} s; the published ceiling is ${r.copy.waitFirst} minutes`);
  assert.ok(wait <= r.waits.firstStepMinutes * 60 + 1, 'the ceiling function covers this request');
  // After the largest overages of the requests that can run at once: the published longest wait.
  env.db.setBucket(id, -r.inFlight * r.largestOverage, env.clock.now());
  const owed = await send(env, token, body);
  assert.equal(owed.status, 429);
  const longest = Number(owed.headers.get('retry-after'));
  assert.ok(longest <= Number(r.copy.waitOverage) * 3600, `told to wait ${longest} s; the published longest wait is ${r.copy.waitOverage} hours`);
  // A request one image or one kilobyte larger is refused with a plain, stable answer that names the limit.
  const moreImages = structuredClone(body);
  moreImages.messages[1].content.push({ type: 'image_url', image_url: { url: 'data:image/png;base64,AAAA' } });
  const moreText = structuredClone(body);
  moreText.messages[1].content[0].text += 'w'.repeat(1000);
  for (const more of [moreImages, moreText]) {
    const refused = await send(env, token, more);
    assert.equal(refused.status, 413);
    const err = (await refused.json()).error;
    assert.equal(err.code, 'premium_request_too_large');
    assert.equal(err.message, TOO_LARGE);
  }
});

test('the longest first wait is per step: a second of the largest steps, sent while the first runs, waits its own share after it', async () => {
  const token = await premiumAccount(env, 'two-at-once');
  const id = accountOf(env, token);
  const r = calculate();
  const ceiling = Number(r.copy.waitFirst) * 60;
  const body = worstAccepted(env);
  env.db.setBucket(id, 0, env.clock.now());
  // The first step waits at most the published per-step ceiling.
  const first = await send(env, token, body);
  assert.equal(first.status, 429);
  const waitA = Number(first.headers.get('retry-after'));
  assert.ok(waitA <= ceiling, `first step: ${waitA} s, ceiling ${ceiling} s`);
  env.clock.advance(waitA * 1000);
  // It runs (the provider holds it), keeping its reservation; a second step comes meanwhile (the planner, a Buddy).
  env.upstream.mode = 'hang';
  const seen = env.upstream.received.length;
  const ac = new AbortController();
  const running = send(env, token, body, ac.signal).catch(() => null);
  try {
    await env.upstream.receivedCount(seen + 1);
    const second = await send(env, token, body);
    assert.equal(second.status, 429);
    const waitB = Number(second.headers.get('retry-after'));
    assert.ok(waitB <= ceiling, `the second step's own wait: ${waitB} s, ceiling ${ceiling} s per step`);
    assert.ok(waitA + waitB > ceiling, 'from when it was sent, the second waits longer than one step: so the copy says "per step"');
    assert.ok(waitA + waitB <= 2 * ceiling, 'and no longer than two steps');
  } finally {
    ac.abort();
    await running;
    env.upstream.mode = 'ok';
    env.upstream.release();
  }
});
