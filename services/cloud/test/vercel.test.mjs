// Check 8.16, the service on Vercel (api/index.mjs, vercel.json): every path
// goes to one Node function that builds the service once per instance; a
// start that fails answers 500 with one plain line and logs the reason without
// any value; the Stripe webhook is verified on the raw body the function reads
// itself; model output streams (the first chunk leaves before the provider has
// finished); only the function's own files are uploaded. Against stand-ins;
// nothing reaches the network.
//   node --test services/cloud/test/vercel.test.mjs

import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { once } from 'node:events';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { join, dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { createHandler } from '../api/index.mjs';
import { FUNCTION_LIMIT_MS, REQUEST_LIMIT_MS, STALE_RESERVATION_MS } from '../src/app.mjs';
import { STORAGE_TIMEOUT_MS } from '../src/db-remote.mjs';
import { loadConfig } from '../src/config.mjs';
import { fakeClock, fakeGoogle, fakeStripe, fakeUpstream, appSignIn, authed, deliver, WEBHOOK_SECRET } from './fakes.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const cloud = join(here, '..');

/** The function on a local server, with stand-ins for Google, Stripe and the model provider. */
async function serve(extraEnv = {}) {
  const clock = fakeClock();
  const google = await fakeGoogle({ clock });
  const stripe = await fakeStripe({ clock });
  const upstream = await fakeUpstream();
  const logs = [];
  const holder = {};
  const server = createServer((req, res) => holder.handler(req, res));
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  const url = `http://127.0.0.1:${server.address().port}`;
  const env = {
    PUBLIC_URL: url,
    SITE_URL: 'http://localhost:4321',
    SESSION_SECRET: 'session-secret-for-tests',
    STRIPE_WEBHOOK_SECRET: WEBHOOK_SECRET,
    DATABASE_PATH: ':memory:',
    LIMIT_SIGN_IN_STARTS: '1000',
    LIMIT_NEW_ACCOUNTS: '1000',
    ...google.env,
    ...stripe.env,
    ...upstream.env,
    ...extraEnv,
  };
  holder.handler = createHandler(env, { now: clock.now, sleep: clock.sleep, log: (l) => logs.push(l) });
  return {
    url,
    clock,
    google,
    stripe,
    upstream,
    logs,
    env,
    handler: holder.handler,
    close: async () => {
      server.closeAllConnections();
      await Promise.all([new Promise((r) => server.close(r)), google.close(), stripe.close(), upstream.close()]);
    },
  };
}

let app;
before(async () => {
  app = await serve();
});
after(async () => app.close());

test('vercel.json: every path to the one function, five minutes at most, the price snapshot included, no build step', () => {
  const v = JSON.parse(readFileSync(join(cloud, 'vercel.json'), 'utf8'));
  assert.deepEqual(v.rewrites, [{ source: '/(.*)', destination: '/api' }]);
  // The price snapshot, and the repository's brand.json (the model names), which the deploy copies in (scripts/cloud-deploy.sh).
  assert.deepEqual(v.functions, { 'api/index.mjs': { maxDuration: 300, includeFiles: '{pricing/**,brand.json}' } });
  assert.ok(readFileSync(join(cloud, '.gitignore'), 'utf8').split('\n').includes('brand.json'), 'the copy is never committed');
  assert.equal(v.buildCommand, '');
  assert.equal(v.installCommand, '');
  assert.equal(v.framework, null);
  // Without an output directory Vercel serves the project root as static files, before any rewrite:
  // the source would be readable at /src/app.mjs. The output is public/, which holds only robots.txt.
  assert.equal(v.outputDirectory, 'public');
  assert.deepEqual(readdirSync(join(cloud, 'public')), ['robots.txt']);
  assert.equal(readFileSync(join(cloud, 'public', 'robots.txt'), 'utf8'), 'User-agent: *\nDisallow: /\n');
  // The three limits, tied: the function's (vercel.json), the provider's a safe margin under it (with the pacing
  // wait and three storage calls of 5 seconds), and the stale rule above both.
  assert.equal(FUNCTION_LIMIT_MS, v.functions['api/index.mjs'].maxDuration * 1000, 'one named number for the function\u2019s limit');
  assert.ok(REQUEST_LIMIT_MS + loadConfig({}).premium.paceHoldMs + 3 * STORAGE_TIMEOUT_MS < FUNCTION_LIMIT_MS, 'the provider\u2019s limit leaves room for the wait and the charge');
  assert.ok(REQUEST_LIMIT_MS <= FUNCTION_LIMIT_MS - 30_000, 'a margin of at least 30 seconds');
  assert.ok(STALE_RESERVATION_MS > FUNCTION_LIMIT_MS && STALE_RESERVATION_MS > REQUEST_LIMIT_MS, 'a stale reservation is older than any function may run');
  assert.ok(!existsSync(join(cloud, 'package.json')), 'no package.json (it would change the workspace lockfile)');
});

test('only the function’s own files are uploaded: never a database, a settings file, a test or a script', () => {
  const lines = readFileSync(join(cloud, '.vercelignore'), 'utf8')
    .split('\n')
    .map((l) => l.trim())
    .filter((l) => l && !l.startsWith('#'));
  assert.deepEqual(lines, ['/*', '!/api', '!/src', '!/pricing', '!/public', '!/brand.json', '!/vercel.json']);
  // Everything the function loads is inside what is uploaded.
  const seen = new Set();
  const walk = (file) => {
    if (seen.has(file)) return;
    seen.add(file);
    assert.ok(['api', 'src'].some((d) => file.startsWith(`${join(cloud, d)}/`)), `${file.slice(cloud.length + 1)} is loaded but not uploaded`);
    const text = readFileSync(file, 'utf8');
    for (const m of text.matchAll(/^import [^'"]*['"](\.{1,2}\/[^'"]+)['"]/gm)) walk(resolve(dirname(file), m[1]));
    for (const m of text.matchAll(/import\(['"](\.{1,2}\/[^'"]+)['"]\)/g)) walk(resolve(dirname(file), m[1]));
  };
  walk(join(cloud, 'api', 'index.mjs'));
  // node:sqlite loads only with the SQLite store, which a Vercel instance never opens.
  for (const file of seen) if (!file.endsWith('/db.mjs')) assert.doesNotMatch(readFileSync(file, 'utf8'), /(from|import\()\s*['"]node:sqlite['"]/, file);
});

test('the service is built once per instance and reused', async () => {
  const health = await fetch(`${app.url}/health`);
  assert.equal(health.status, 200);
  const first = await app.handler.service;
  await (await fetch(`${app.url}/health`)).arrayBuffer();
  assert.equal(await app.handler.service, first, 'the same service');
});

test('a start that fails answers 500 with one plain line; the log says why without any value', async () => {
  for (const [env, why] of [
    [{ STRIPE_SECRET_KEY: 'sk_live_standin_0123456789' }, /^the service could not start: Refused to start with a live Stripe key\. Missing: STRIPE_LIVE=yes; /],
    [{ VERCEL: '1' }, /^the service could not start: The service needs the remote store on Vercel: set SUPABASE_URL, SUPABASE_PUBLISHABLE_KEY, FLOWSHIP_DB_TOKEN\.$/],
    [{ SUPABASE_URL: 'https://db.flowship.example', FLOWSHIP_DB_TOKEN: 'door-token-standin-0123456789abcdef0123456789' }, /^the service could not start: Refused to start: the remote store needs .+ Missing: SUPABASE_PUBLISHABLE_KEY\.$/],
  ]) {
    const broken = await serve(env);
    try {
      for (let i = 0; i < 2; i++) {
        const res = await fetch(`${broken.url}/health`);
        assert.equal(res.status, 500);
        assert.equal(await res.text(), 'The FlowShip service could not start. Its log says why.\n');
      }
      assert.equal(broken.logs.length, 1, 'said once');
      assert.match(broken.logs[0], why);
      for (const value of Object.values(env)) if (value.length > 3) assert.ok(!broken.logs[0].includes(value), 'no value in the log');
    } finally {
      await broken.close();
    }
  }
});

test('a failed start is not kept: after a few seconds the next request tries again', async () => {
  const { START_RETRY_MS } = await import('../api/index.mjs');
  assert.ok(START_RETRY_MS >= 1000 && START_RETRY_MS <= 10_000, 'a few seconds');
  // A start that fails for a moment (here: the price snapshot cannot be read).
  const s = await serve({ PRICING_SNAPSHOT: join(cloud, 'pricing', 'snapshot-1999-01-01.json') });
  try {
    assert.equal((await fetch(`${s.url}/health`)).status, 500);
    assert.deepEqual(s.logs, ['the service could not start: Error while starting']);
    delete s.env.PRICING_SNAPSHOT;
    assert.equal((await fetch(`${s.url}/health`)).status, 500, 'within the wait it does not try again');
    assert.equal(s.logs.length, 1);
    s.clock.advance(START_RETRY_MS);
    const res = await fetch(`${s.url}/health`);
    assert.equal(res.status, 200, 'the next request after the wait starts it');
    assert.equal((await res.json()).ok, true);
  } finally {
    await s.close();
  }
});

test('the Stripe webhook is verified on the raw body the function reads itself', async () => {
  const event = app.stripe.event('invoice.paid', { id: 'in_raw', object: 'invoice', subscription: null });
  const r = await deliver(app.url, event, WEBHOOK_SECRET, { timestamp: Math.floor(app.clock.now() / 1000) });
  assert.equal(r.status, 200, JSON.stringify(r.body));
  // One byte changed after signing: the signature no longer matches the raw body.
  const other = app.stripe.event('invoice.paid', { id: 'in_raw_2', object: 'invoice', status: 'active', subscription: null });
  const tampered = await deliver(app.url, other, WEBHOOK_SECRET, { timestamp: Math.floor(app.clock.now() / 1000), tamper: true });
  assert.equal(tampered.status, 400);
  assert.equal(tampered.body.error.code, 'bad_signature');
});

test('model output streams: the first chunk leaves before the provider has finished', async () => {
  const ctx = { url: app.url, google: app.google };
  const { token } = await appSignIn(ctx, { sub: 'streaming' });
  const { account } = await (await fetch(`${app.url}/account`, { headers: authed(token) })).json();
  const service = await app.handler.service;
  await service.store.putGrant(account, 'Streaming test', app.clock.now());
  app.upstream.mode = 'headers';
  try {
    const res = await fetch(`${app.url}/v1/chat/completions`, { method: 'POST', headers: authed(token), body: JSON.stringify({ model: 'flow-clipper', stream: true, messages: [{ role: 'user', content: 'Hi' }] }) });
    assert.equal(res.status, 200);
    assert.match(res.headers.get('content-type'), /text\/event-stream/);
    const reader = res.body.getReader();
    const first = await Promise.race([reader.read(), new Promise((_, reject) => setTimeout(() => reject(new Error('no chunk within 3 s')), 3000))]);
    assert.match(new TextDecoder().decode(first.value), /: held/);
    assert.equal(app.upstream.open.size, 1, 'the provider is still sending');
    await reader.cancel();
  } finally {
    app.upstream.mode = 'ok';
    app.upstream.release();
  }
});
