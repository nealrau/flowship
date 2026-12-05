// Decision L51: the names the app shows for Premium (brand.json) are what the
// service really sends, or it says so; and without brand.json only the model
// routes stop.
//   node --test services/cloud/test/names.test.mjs

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { cpSync, mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { loadConfig } from '../src/config.mjs';
import { createService } from '../src/app.mjs';
import { MISMATCH_LINE, MISSING_LINE, loadPremiumNames, namesFrom, premiumMismatch } from '../src/models.mjs';
import { appSignIn, authed, brandModels, deliver, premiumAccount, standInNames, startAll } from './fakes.mjs';

const cloud = join(dirname(fileURLToPath(import.meta.url)), '..');

test('the defaults agree with brand.json: Claude directly and through OpenRouter, and OpenAI, each route from FlowShip to the models’ maker', () => {
  const names = namesFrom(brandModels());
  assert.deepEqual(
    names.routes.map((r) => [r.provider, r.route.map((s) => s.company)]),
    [
      ['anthropic', ['FlowShip', 'Anthropic']],
      ['openrouter', ['FlowShip', 'OpenRouter', 'Anthropic']],
      ['openai', ['FlowShip', 'OpenAI']],
    ],
  );
  // With all three keys set, every provider's models and address agree with brand.json.
  const all = loadConfig({ OPENROUTER_KEY: 'k', ANTHROPIC_KEY: 'k', OPENAI_KEY: 'k' });
  assert.deepEqual(premiumMismatch(all, names), []);
  for (const p of ['anthropic', 'openai', 'openrouter']) assert.deepEqual(names.providers[p].models, all.providers[p].models, `${p}: strongest first`);
  assert.deepEqual(names.providers.openai.runsOn, ['GPT-6.2 Sol', 'GPT-6 Luna']);
  assert.deepEqual(names.providers.anthropic.runsOn, ['Claude Sonnet 5.5', 'Claude Haiku 5.5']);
  // UPSTREAM_API_KEY is still taken as OpenRouter's key.
  assert.equal(loadConfig({ UPSTREAM_API_KEY: 'old' }).providers.openrouter.apiKey, 'old');
  assert.equal(loadConfig({ UPSTREAM_API_KEY: 'old', OPENROUTER_KEY: 'new' }).providers.openrouter.apiKey, 'new');
});

test('a different model or host is named; live mode refuses with one plain line, test mode warns', async () => {
  const env = await startAll();
  try {
    const names = namesFrom(brandModels()); // the real route: openrouter.ai, while the stand-in listens locally
    const otherModels = loadConfig({ OPENROUTER_KEY: 'k', OPENAI_KEY: 'k', PREMIUM_MODELS: 'openai/gpt-6.2,openai/gpt-6.2-mini', OPENAI_MODELS: 'gpt-6.2-astra,gpt-6-luna' });
    const problems = premiumMismatch(otherModels, names);
    assert.ok(problems.some((p) => p.includes('PREMIUM_MODELS is openai/gpt-6.2')), problems.join('; '));
    assert.ok(problems.some((p) => p.includes('OPENAI_MODELS is gpt-6.2-astra')), problems.join('; '));
    // A provider whose key is not set is not checked.
    assert.ok(!problems.some((p) => p.includes('ANTHROPIC')), problems.join('; '));
    assert.ok(premiumMismatch(env.config, names).some((p) => p.includes("brand.json's route says openrouter.ai (OpenRouter)")));

    const live = { ...env.config, stripe: { ...env.config.stripe, mode: 'live' } };
    assert.throws(() => createService({ config: live, store: env.store, snapshot: env.snapshot, names }), (e) => e.message === MISMATCH_LINE);

    const lines = [];
    const service = createService({ config: env.config, store: env.store, snapshot: env.snapshot, names, log: (l) => lines.push(l) });
    assert.ok(service.handler);
    assert.equal(lines.filter((l) => l.startsWith(`warning: ${MISMATCH_LINE}`)).length, 1, lines.join('\n'));
  } finally {
    await env.close();
  }
});

test('when the route goes to OpenRouter, the request is pinned to the route\u2019s company and no other', async () => {
  // The route as brand.json writes it (OpenRouter with its pin), at the stand-in's address.
  const models = brandModels();
  const pinnedNames = (url) => namesFrom({ ...models, premiumRoute: { routes: models.premiumRoute.routes.map((r) => ({ ...r, route: r.route.map((s) => (s.host ? { ...s, host: new URL(url).host } : s)) })) } });
  const env = await startAll({}, { names: pinnedNames });
  try {
    const token = await premiumAccount(env, 'pin-1');
    const res = await fetch(`${env.url}/v1/chat/completions`, { method: 'POST', headers: authed(token), body: JSON.stringify({ model: 'x', messages: [{ role: 'user', content: 'Hi' }], provider: { order: ['azure'] } }) });
    assert.equal(res.status, 200);
    const sent = JSON.parse(env.upstream.received.at(-1).text);
    assert.deepEqual(sent.provider, { order: ['anthropic'], allow_fallbacks: false }, 'the service\u2019s pin, never the caller\u2019s');
  } finally {
    await env.close();
  }
  // The stand-in names the other tests use carry no pin, so nothing extra is sent there.
  assert.ok(standInNames('http://127.0.0.1:1').routes.every((r) => r.route.every((s) => !('provider' in s))));
});

test('without brand.json the service still signs in and takes Stripe’s events; the model routes answer 503, and nobody can buy', async () => {
  const lines = [];
  const env = await startAll({}, { names: loadPremiumNames({ places: [new URL('file:///nowhere/brand.json')], log: (l) => lines.push(l) }) });
  try {
    assert.deepEqual(lines, [MISSING_LINE]);
    // Sign-in works; a new purchase is refused, since its models could not be served (fu/paid item D).
    const { token } = await appSignIn(env, { sub: 'no-brand-1' });
    assert.ok(token);
    const buy = await fetch(`${env.url}/billing/checkout`, { method: 'POST', headers: authed(token) });
    assert.equal(buy.status, 503);
    assert.equal((await buy.json()).error.code, 'premium_not_ready');
    // Stripe's events still apply: a plan bought before keeps its Premium.
    const { account: id } = await (await fetch(`${env.url}/account`, { headers: authed(token) })).json();
    await env.store.setCustomer(id, 'cus_no_brand', env.clock.now());
    env.stripe.customers.set('cus_no_brand', { id: 'cus_no_brand', object: 'customer', livemode: false, metadata: { account: id } });
    const [created] = env.stripe.addSubscription('cus_no_brand', { account: id });
    assert.equal((await deliver(env.url, created, env.webhookSecret, { timestamp: Math.floor(env.clock.now() / 1000) })).status, 200);
    const account = await (await fetch(`${env.url}/account`, { headers: authed(token) })).json();
    assert.equal(account.plan, 'premium', 'the webhook turned Premium on');
    for (const [method, path] of [['GET', '/v1/models'], ['POST', '/v1/chat/completions']]) {
      const res = await fetch(`${env.url}${path}`, { method, headers: authed(token), body: method === 'POST' ? JSON.stringify({ messages: [{ role: 'user', content: 'Hi' }] }) : undefined });
      assert.equal(res.status, 503, path);
      assert.equal((await res.json()).error.code, 'models_not_configured', path);
    }
    const health = await (await fetch(`${env.url}/health`)).json();
    assert.equal(health.premium, false);
  } finally {
    await env.close();
  }
});

test('started as `node server.mjs` without brand.json: it runs, and its log has one plain line about it, no stack trace', async () => {
  const tmp = mkdtempSync(join(tmpdir(), 'flowship-no-brand-'));
  try {
    // services/cloud as a deployment from that folder would have it, without brand.json there or above.
    const dest = join(tmp, 'services', 'cloud');
    cpSync(join(cloud, 'src'), join(dest, 'src'), { recursive: true });
    cpSync(join(cloud, 'pricing'), join(dest, 'pricing'), { recursive: true });
    const child = spawn(process.execPath, [join(dest, 'src', 'server.mjs')], {
      env: { PATH: process.env.PATH, PORT: '0', DATABASE_PATH: ':memory:' },
      stdio: ['ignore', 'pipe', 'pipe'],
    });
    let out = '';
    let err = '';
    child.stdout.on('data', (d) => (out += d));
    child.stderr.on('data', (d) => (err += d));
    const started = await new Promise((resolve) => {
      const timer = setTimeout(() => resolve(false), 15_000);
      child.stdout.on('data', () => {
        if (out.includes('FlowShip cloud service on')) {
          clearTimeout(timer);
          resolve(true);
        }
      });
      child.on('exit', () => {
        clearTimeout(timer);
        resolve(false);
      });
    });
    child.kill('SIGTERM');
    await new Promise((r) => (child.exitCode !== null ? r() : child.on('exit', r)));
    assert.ok(started, `it started: ${out}${err}`);
    assert.equal(out.split('\n').filter((l) => l === MISSING_LINE).length, 1, out);
    assert.doesNotMatch(out + err, /\n\s+at\s|Error:/, 'no stack trace');
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});
