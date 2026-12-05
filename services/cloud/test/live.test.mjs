// Check 8.10: Stripe live mode. The service takes a live key only with every
// condition of live mode met, and otherwise stops with one plain line that
// names what is missing; one mode per running service (an answer or an event
// of the other mode is refused); a local webhook secret works only on this
// computer; the health address never calls Stripe; the image for an
// always-on host holds everything the service needs. The billing suite runs
// in both modes (billing.test.mjs). No real key is used and nothing reaches Stripe.
//   node --test services/cloud/test/live.test.mjs services/cloud/test/billing.test.mjs

import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { once } from 'node:events';
import { spawnSync } from 'node:child_process';
import { readFileSync, existsSync } from 'node:fs';
import { join, dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { LIVE_PUBLIC_URL, LIVE_SITE_URL, NO_NETWORK, startAll } from './fakes.mjs';
import { STRIPE_API_VERSION, isPrivateHost, isPublicHttpsUrl, loadConfig, missingSettings, stripeRefusal } from '../src/config.mjs';
import { stripeClient } from '../src/stripe.mjs';
import { loadSnapshot } from '../src/meter.mjs';
import { PLAN } from '../src/plan.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const cloud = join(here, '..');

/** Everything live mode needs (stand-ins: no real key or secret). */
const LIVE = {
  STRIPE_SECRET_KEY: 'sk_live_standin',
  STRIPE_LIVE: 'yes',
  PUBLIC_URL: LIVE_PUBLIC_URL,
  STRIPE_WEBHOOK_SECRET: 'whsec_live_standin',
  SESSION_SECRET: 'x'.repeat(32),
  DATABASE_PATH: '/data/cloud.sqlite',
  STRIPE_PRICE_ID: 'price_live_premium',
  SITE_URL: LIVE_SITE_URL,
  ALLOWED_ORIGINS: LIVE_SITE_URL,
  STRIPE_PORTAL_CONFIGURATION: 'bpc_live_standin',
};
const without = (key) => Object.fromEntries(Object.entries(LIVE).filter(([k]) => k !== key));

const MISSING = {
  key: 'STRIPE_SECRET_KEY in the form sk_live_ or rk_live_ followed by letters and digits',
  live: 'STRIPE_LIVE=yes',
  url: 'PUBLIC_URL on https at a public address (not loopback, a private address, or a .local or .test name)',
  secret: 'STRIPE_WEBHOOK_SECRET from the Stripe webhook endpoint (whsec_, not whsec_local_)',
  session: 'SESSION_SECRET of at least 32 characters',
  db: 'the remote store (SUPABASE_URL, SUPABASE_PUBLISHABLE_KEY, FLOWSHIP_DB_TOKEN) or DATABASE_PATH set to a file, not memory',
  price: 'STRIPE_PRICE_ID',
  site: 'SITE_URL on https at a public address',
  origins: "ALLOWED_ORIGINS set to the site's https address, with no localhost entry",
  api: 'STRIPE_API_BASE unset (live mode talks only to Stripe, https://api.stripe.com)',
  portal: 'STRIPE_PORTAL_CONFIGURATION from the setup command',
};
const refused = (...items) => `Refused to start with a live Stripe key. Missing: ${items.join('; ')}.`;
const TEST_KEY_LIVE = 'Refused to start: STRIPE_LIVE=yes is set, but STRIPE_SECRET_KEY is not a live key (sk_live_ or rk_live_). For test mode, remove STRIPE_LIVE.';
const LOCAL_SECRET =
  'Refused to start: STRIPE_WEBHOOK_SECRET is a local secret (whsec_local_), which works only when HOST and PUBLIC_URL are on this computer (http on 127.0.0.1, localhost or ::1). Use the signing secret of the Stripe webhook endpoint.';

test('the tests cannot reach the network: fetch refuses every address off this computer', async () => {
  for (const url of ['https://api.stripe.com/v1/customers', 'https://oauth2.googleapis.com/token', 'https://openrouter.ai/api/v1/chat/completions', new URL('https://api.stripe.com/v1/events')]) {
    await assert.rejects(() => fetch(url), /no network in tests/, String(url));
  }
});

test('with everything set, a live key runs in live mode', () => {
  const config = loadConfig(LIVE);
  assert.equal(config.stripe.mode, 'live');
  assert.equal(config.stripe.secretKey, 'sk_live_standin');
  assert.equal(loadConfig({ ...LIVE, STRIPE_SECRET_KEY: 'rk_live_standin' }).stripe.mode, 'live', 'a restricted live key too');
  assert.equal(loadConfig({}).stripe.mode, 'test', 'nothing set: test mode, as before');
});

test('the refusal table: each missing condition of live mode stops the service with one line that names it', () => {
  const rows = [
    [without('STRIPE_LIVE'), [MISSING.live]],
    [{ ...LIVE, STRIPE_LIVE: 'true' }, [MISSING.live]],
    [{ ...LIVE, STRIPE_LIVE: 'YES' }, [MISSING.live]],
    [without('PUBLIC_URL'), [MISSING.url]],
    [{ ...LIVE, PUBLIC_URL: 'http://cloud.flowship.example' }, [MISSING.url]],
    [{ ...LIVE, PUBLIC_URL: 'https://localhost:8787' }, [MISSING.url]],
    [{ ...LIVE, PUBLIC_URL: 'https://app.localhost' }, [MISSING.url]],
    [{ ...LIVE, PUBLIC_URL: 'https://127.0.0.1' }, [MISSING.url]],
    [{ ...LIVE, PUBLIC_URL: 'https://[::1]:8787' }, [MISSING.url]],
    [{ ...LIVE, PUBLIC_URL: 'https://10.0.0.5' }, [MISSING.url]],
    [{ ...LIVE, PUBLIC_URL: 'https://172.20.1.1' }, [MISSING.url]],
    [{ ...LIVE, PUBLIC_URL: 'https://192.168.1.20' }, [MISSING.url]],
    [{ ...LIVE, PUBLIC_URL: 'https://169.254.169.254' }, [MISSING.url]],
    [{ ...LIVE, PUBLIC_URL: 'https://100.64.0.1' }, [MISSING.url]],
    [{ ...LIVE, PUBLIC_URL: 'https://[fd12::1]' }, [MISSING.url]],
    [{ ...LIVE, PUBLIC_URL: 'https://[fe80::1]' }, [MISSING.url]],
    [{ ...LIVE, PUBLIC_URL: 'https://flowship.local' }, [MISSING.url]],
    [{ ...LIVE, PUBLIC_URL: 'https://cloud.test' }, [MISSING.url]],
    [{ ...LIVE, PUBLIC_URL: 'https://cloudbox' }, [MISSING.url]],
    [{ ...LIVE, PUBLIC_URL: 'not a url' }, [MISSING.url]],
    [without('STRIPE_WEBHOOK_SECRET'), [MISSING.secret]],
    [{ ...LIVE, STRIPE_WEBHOOK_SECRET: 'whsec_local_0123456789abcdef' }, [MISSING.secret]],
    [{ ...LIVE, STRIPE_WEBHOOK_SECRET: 'whsec_live_standin,whsec_local_0123' }, [MISSING.secret]],
    [{ ...LIVE, STRIPE_WEBHOOK_SECRET: 'secret-from-somewhere' }, [MISSING.secret]],
    [without('SESSION_SECRET'), [MISSING.session]],
    [{ ...LIVE, SESSION_SECRET: 'x'.repeat(31) }, [MISSING.session]],
    [{ ...LIVE, DATABASE_PATH: ':memory:' }, [MISSING.db]],
    [{ ...LIVE, DATABASE_PATH: 'file::memory:?cache=shared' }, [MISSING.db]],
    [{ ...LIVE, DATABASE_PATH: 'file:cloud.sqlite?mode=memory' }, [MISSING.db]],
    [without('STRIPE_PRICE_ID'), [MISSING.price]],
    [without('SITE_URL'), [MISSING.site]],
    [{ ...LIVE, SITE_URL: 'http://flowship.example' }, [MISSING.site]],
    [{ ...LIVE, SITE_URL: 'http://localhost:4321' }, [MISSING.site]],
    [{ ...LIVE, SITE_URL: 'https://192.168.1.20' }, [MISSING.site]],
    [without('ALLOWED_ORIGINS'), [MISSING.origins]],
    [{ ...LIVE, ALLOWED_ORIGINS: `${LIVE_SITE_URL},http://localhost:1420` }, [MISSING.origins]],
    [{ ...LIVE, ALLOWED_ORIGINS: 'https://localhost:4321' }, [MISSING.origins]],
    [{ ...LIVE, ALLOWED_ORIGINS: 'http://flowship.example' }, [MISSING.origins]],
    [{ ...LIVE, STRIPE_API_BASE: 'https://stripe.example.com' }, [MISSING.api]],
    // Not even a stand-in on this computer: a live key goes to Stripe only (the tests pass a stand-in as a parameter).
    [{ ...LIVE, STRIPE_API_BASE: 'http://127.0.0.1:12111' }, [MISSING.api]],
    [{ ...LIVE, STRIPE_API_BASE: 'https://api.stripe.com' }, [MISSING.api]],
    [without('STRIPE_PORTAL_CONFIGURATION'), [MISSING.portal]],
    [{ ...LIVE, STRIPE_PORTAL_CONFIGURATION: 'portal' }, [MISSING.portal]],
    [{ ...LIVE, STRIPE_SECRET_KEY: 'sk_live_with-a-dash' }, [MISSING.key]],
    [{ STRIPE_SECRET_KEY: 'sk_live_standin' }, [MISSING.live, MISSING.url, MISSING.secret, MISSING.session, MISSING.price, MISSING.site, MISSING.origins, MISSING.portal]],
  ];
  for (const [env, items] of rows) {
    let message = '';
    try {
      loadConfig(env);
    } catch (error) {
      message = error.message;
    }
    assert.equal(message, refused(...items), JSON.stringify(env));
    assert.ok(!message.includes('\n'), 'one line');
    assert.ok(!message.includes('standin') && !message.includes('xxxxxxxx'), 'no key or secret in it');
  }
  // The remote store instead of a file is fine, even with DATABASE_PATH in memory.
  const remote = { SUPABASE_URL: 'https://db.flowship.example', SUPABASE_PUBLISHABLE_KEY: 'sb_publishable_standin', FLOWSHIP_DB_TOKEN: 't'.repeat(40) };
  assert.equal(loadConfig({ ...LIVE, ...remote, DATABASE_PATH: ':memory:' }).stripe.mode, 'live');
  assert.deepEqual(loadConfig({ ...LIVE, ...remote }).storage.remote, { url: 'https://db.flowship.example', key: 'sb_publishable_standin', token: 't'.repeat(40) });
  // An unset DATABASE_PATH is the default file, which is fine; several https origins are fine.
  assert.equal(loadConfig(without('DATABASE_PATH')).stripe.mode, 'live');
  assert.equal(loadConfig({ ...LIVE, ALLOWED_ORIGINS: `${LIVE_SITE_URL},https://www.flowship.example` }).stripe.mode, 'live');
  // Checkout and the portal send the customer back to the real site.
  assert.equal(loadConfig(LIVE).siteUrl, LIVE_SITE_URL);
});

test('in test mode STRIPE_API_BASE may be only Stripe or an address on this computer, so a test key goes nowhere else', () => {
  const test = { STRIPE_SECRET_KEY: 'sk_test_standin' };
  const refused = 'Refused to start: STRIPE_API_BASE may be only Stripe (https://api.stripe.com) or an address on this computer (127.0.0.1, localhost or ::1).';
  for (const base of ['https://api.stripe.com', 'https://api.stripe.com/', 'http://127.0.0.1:12345', 'http://localhost:9', 'http://[::1]:8080', 'https://localhost:4430']) {
    assert.doesNotThrow(() => loadConfig({ ...test, STRIPE_API_BASE: base }), base);
  }
  for (const base of ['https://evil.example', 'https://api.stripe.com.evil.example', 'http://api.stripe.com', 'https://api.stripe.com@evil.example', 'https://user:pass@api.stripe.com', 'https://api.stripe.com/v2', 'https://api.stripe.com:8443', 'http://10.0.0.5', 'ftp://127.0.0.1', 'not an address']) {
    assert.throws(() => loadConfig({ ...test, STRIPE_API_BASE: base }), { message: refused }, base);
  }
  // Unset: Stripe itself.
  assert.equal(loadConfig(test).stripe.apiBase, 'https://api.stripe.com');
});

test('the remote store needs all three settings or none, an https address and a token the door takes', () => {
  const all = { SUPABASE_URL: 'https://db.flowship.example', SUPABASE_PUBLISHABLE_KEY: 'sb_publishable_standin', FLOWSHIP_DB_TOKEN: 't'.repeat(40) };
  const line = (missing) => `Refused to start: the remote store needs SUPABASE_URL, SUPABASE_PUBLISHABLE_KEY and FLOWSHIP_DB_TOKEN together, or none of them. Missing: ${missing}.`;
  for (const [env, message] of [
    [{ SUPABASE_URL: all.SUPABASE_URL }, line('SUPABASE_PUBLISHABLE_KEY, FLOWSHIP_DB_TOKEN')],
    [{ FLOWSHIP_DB_TOKEN: all.FLOWSHIP_DB_TOKEN }, line('SUPABASE_URL, SUPABASE_PUBLISHABLE_KEY')],
    [{ ...all, SUPABASE_PUBLISHABLE_KEY: ' ' }, line('SUPABASE_PUBLISHABLE_KEY')],
    [{ ...all, SUPABASE_URL: 'http://db.flowship.example' }, 'Refused to start: SUPABASE_URL must be an https address.'],
    [{ ...all, FLOWSHIP_DB_TOKEN: 'short' }, 'Refused to start: FLOWSHIP_DB_TOKEN is shorter than 32 characters.'],
  ]) {
    assert.throws(() => loadConfig(env), { message }, JSON.stringify(Object.keys(env)));
    assert.ok(!message.includes('t'.repeat(40)) && !message.includes('standin'), 'no value is named');
  }
  assert.equal(loadConfig({}).storage.remote, null, 'none of them: the SQLite file');
  assert.ok(loadConfig(all).storage.remote, 'all three: the remote store');
  // On Vercel (no disk) the status page names the three settings when they are missing.
  const missing = (env) => missingSettings(loadConfig(env)).find((m) => m.feature === 'Storage')?.missing;
  assert.deepEqual(missing({ VERCEL: '1' }), ['SUPABASE_URL', 'SUPABASE_PUBLISHABLE_KEY', 'FLOWSHIP_DB_TOKEN']);
  assert.equal(missing({ VERCEL: '1', ...all }), undefined);
  assert.equal(missing({}), undefined, 'on this Mac the SQLite file needs nothing');
  // Behind Vercel's edge the client address is the last X-Forwarded-For entry, unless TRUST_PROXY says otherwise.
  assert.equal(loadConfig({ VERCEL: '1' }).trustProxy, 1);
  assert.equal(loadConfig({ VERCEL: '1', TRUST_PROXY: '2' }).trustProxy, 2);
  assert.equal(loadConfig({}).trustProxy, 0);
});

test('STRIPE_LIVE=yes without a live key is refused: a production service never runs on test money unnoticed', () => {
  for (const key of ['sk_test_standin', 'rk_test_standin', '', 'pk_live_standin']) {
    assert.equal(stripeRefusal({ ...LIVE, STRIPE_SECRET_KEY: key }), TEST_KEY_LIVE, key);
    assert.throws(() => loadConfig({ ...LIVE, STRIPE_SECRET_KEY: key }), { message: TEST_KEY_LIVE });
  }
  // A test key without the switch is test mode, as before.
  assert.equal(loadConfig({ ...without('STRIPE_LIVE'), STRIPE_SECRET_KEY: 'sk_test_standin' }).stripe.mode, 'test');
});

test('a local webhook secret works only with HOST and PUBLIC_URL on this computer', () => {
  const local = { STRIPE_SECRET_KEY: 'sk_test_standin', STRIPE_WEBHOOK_SECRET: 'whsec_local_0123456789abcdef' };
  for (const ok of [{}, { HOST: '127.0.0.1', PUBLIC_URL: 'http://127.0.0.1:8787' }, { HOST: 'localhost', PUBLIC_URL: 'http://localhost:9000' }, { HOST: '::1', PUBLIC_URL: 'http://[::1]:8787' }]) {
    assert.equal(stripeRefusal({ ...local, ...ok }), '', JSON.stringify(ok));
  }
  for (const bad of [
    { HOST: '0.0.0.0' },
    { HOST: '10.0.0.5', PUBLIC_URL: 'http://10.0.0.5:8787' },
    { PUBLIC_URL: 'https://cloud.flowship.example' },
    { PUBLIC_URL: 'https://localhost:8787' },
    { HOST: '0.0.0.0', PUBLIC_URL: 'http://127.0.0.1:8787' },
  ]) {
    assert.throws(() => loadConfig({ ...local, ...bad }), { message: LOCAL_SECRET }, JSON.stringify(bad));
  }
  // A real signing secret may run a hosted test-mode service.
  assert.equal(loadConfig({ STRIPE_SECRET_KEY: 'sk_test_standin', STRIPE_WEBHOOK_SECRET: 'whsec_standin', HOST: '0.0.0.0', PUBLIC_URL: 'https://staging.flowship.example' }).stripe.mode, 'test');
});

test('the address checks: public https only, never this computer or a private network', () => {
  for (const url of ['https://cloud.flowship.example', 'https://flowship.app/x', 'https://203.0.113.9', 'https://[2001:db8::1]']) assert.equal(isPublicHttpsUrl(url), true, url);
  for (const host of ['10.1.2.3', '172.16.0.1', '172.31.255.255', '192.168.0.1', '169.254.1.1', '100.100.0.1', '0.0.0.0', '::', 'fc00::1', 'fe80::1', '::ffff:10.0.0.1', 'box.local', 'cloud.test', 'intranet']) assert.equal(isPrivateHost(host), true, host);
  for (const host of ['172.32.0.1', '8.8.8.8', 'cloud.flowship.example']) assert.equal(isPrivateHost(host), false, host);
});

/** Runs the server as its own process (fetch blocked off this computer); it must stop before it listens. */
function startServer(env) {
  return spawnSync(process.execPath, ['--import', NO_NETWORK, join(cloud, 'src', 'server.mjs')], { env: { PATH: process.env.PATH, PORT: '1', ...env }, encoding: 'utf8', timeout: 20_000 });
}

test('the server stops at start with exactly that one line, and exit code 1', () => {
  const cases = [
    [{ STRIPE_SECRET_KEY: 'sk_live_standin' }, refused(MISSING.live, MISSING.url, MISSING.secret, MISSING.session, MISSING.price, MISSING.site, MISSING.origins, MISSING.portal)],
    [{ ...without('STRIPE_LIVE') }, refused(MISSING.live)],
    [{ ...LIVE, STRIPE_SECRET_KEY: 'sk_test_standin' }, TEST_KEY_LIVE],
    [{ STRIPE_SECRET_KEY: 'sk_test_standin', STRIPE_WEBHOOK_SECRET: 'whsec_local_0123', HOST: '0.0.0.0' }, LOCAL_SECRET],
  ];
  for (const [env, line] of cases) {
    const run = startServer(env);
    assert.equal(run.status, 1, run.stderr);
    assert.equal(run.stderr, `${line}\n`);
    assert.equal(run.stdout, '', 'it never started listening');
    assert.ok(!run.stderr.includes('sk_live_standin') && !run.stderr.includes('whsec_'.concat('local_0123')), 'no key or secret is printed');
  }
});

/** A tiny stand-in that answers every request with `body`. */
async function answering(body) {
  const server = createServer((req, res) => {
    res.writeHead(200, { 'content-type': 'application/json' });
    res.end(JSON.stringify(body));
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  return { url: `http://127.0.0.1:${server.address().port}`, close: () => new Promise((r) => server.close(r)) };
}

test('one mode per client: an answer of the other mode is refused', async () => {
  const cases = [
    ['live', 'sk_live_standin', { id: 'cus_1', object: 'customer', livemode: false }],
    ['live', 'sk_live_standin', { id: 'cus_1', object: 'customer' }],
    ['live', 'sk_live_standin', { object: 'list', data: [{ id: 'sub_1', object: 'subscription', livemode: true }, { id: 'sub_2', object: 'subscription', livemode: false }] }],
    ['test', 'sk_test_standin', { id: 'cus_1', object: 'customer', livemode: true }],
    ['test', 'sk_test_standin', { object: 'list', data: [{ id: 'sub_1', object: 'subscription', livemode: true }] }],
  ];
  for (const [mode, secretKey, body] of cases) {
    const s = await answering(body);
    try {
      const client = stripeClient({ secretKey, apiBase: s.url, version: STRIPE_API_VERSION, mode });
      await assert.rejects(() => client.request('GET', '/v1/customers/cus_1'), { code: 'wrong_mode' }, `${mode} ${JSON.stringify(body)}`);
    } finally {
      await s.close();
    }
  }
  // The same mode passes; a deleted stub carries no mode and passes in both.
  for (const [mode, secretKey, livemode] of [['live', 'sk_live_standin', true], ['test', 'sk_test_standin', false]]) {
    for (const body of [{ id: 'cus_1', object: 'customer', livemode }, { id: 'cus_1', object: 'customer', deleted: true }, { object: 'list', data: [{ id: 'x', livemode }] }]) {
      const s = await answering(body);
      try {
        await stripeClient({ secretKey, apiBase: s.url, version: STRIPE_API_VERSION, mode }).request('GET', '/v1/customers/cus_1');
      } finally {
        await s.close();
      }
    }
  }
});

let live;
let plain;
before(async () => {
  live = await startAll({}, { mode: 'live', providers: 'all' });
  plain = await startAll({ STRIPE_SECRET_KEY: '', STRIPE_PRICE_ID: '', UPSTREAM_API_KEY: '' });
});
after(async () => {
  await live.close();
  await plain.close();
});

test('the health address answers without touching Stripe, and says only whether Premium can be bought and which provider keys are not set', async () => {
  for (const env of [live, plain]) {
    const before = env.stripe.requests.length;
    const res = await fetch(`${env.url}/health`);
    assert.equal(res.status, 200);
    const body = await res.json();
    assert.deepEqual(Object.keys(body).sort(), ['ok', 'premium', 'providersMissing']);
    // Names of settings only, never a value.
    assert.ok(body.providersMissing.every((n) => ['OPENROUTER_KEY', 'ANTHROPIC_KEY', 'OPENAI_KEY'].includes(n)), JSON.stringify(body.providersMissing));
    assert.equal(body.ok, true);
    assert.equal(body.premium, env === live, env === live ? 'everything set: Premium can be bought' : 'missing settings: it cannot');
    assert.equal(env.stripe.requests.length, before, 'no Stripe request');
  }
  // What is missing stays on the service's own page.
  const page = await (await fetch(`${plain.url}/`)).text();
  assert.match(page, /Stripe test mode/);
  assert.match(page, /STRIPE_SECRET_KEY/);
  assert.match(await (await fetch(`${live.url}/`)).text(), /^FlowShip cloud service \(Stripe live mode\)\.\n\nEverything is set\./);
});

test('a live service refuses a test-mode event, and a test service a live-mode one, even when correctly signed', async () => {
  const { deliver } = await import('./fakes.mjs');
  for (const env of [live, plain]) {
    const own = env.stripe.event('customer.subscription.updated', { id: 'sub_unknown', object: 'subscription' });
    const other = { ...own, id: `${own.id}_other`, livemode: !own.livemode };
    const refusedEvent = await deliver(env.url, other, env.webhookSecret, { timestamp: Math.floor(env.clock.now() / 1000) });
    assert.equal(refusedEvent.status, 400);
    assert.equal(refusedEvent.body.error.code, 'wrong_mode');
    assert.equal(env.db.raw.prepare('SELECT COUNT(*) AS n FROM webhook_events WHERE id = ?').get(other.id).n, 0, 'not recorded as processed');
  }
});

test('the service page shows the mode and what is missing to this computer only; anyone else gets the name and ok', async () => {
  const { isLocalRequest } = await import('../src/app.mjs');
  const req = (address, headers = {}) => ({ socket: { remoteAddress: address }, headers });
  for (const a of ['127.0.0.1', '::1', '::ffff:127.0.0.1']) assert.equal(isLocalRequest(req(a)), true, a);
  for (const a of ['203.0.113.5', '10.0.0.2', '172.17.0.1', '192.168.1.4', '']) assert.equal(isLocalRequest(req(a)), false, a);
  // A proxy on the same machine forwards everyone from loopback: a forwarded request is never local.
  for (const h of [{ 'x-forwarded-for': '203.0.113.5' }, { forwarded: 'for=203.0.113.5' }, { 'x-real-ip': '203.0.113.5' }]) assert.equal(isLocalRequest(req('127.0.0.1', h)), false, JSON.stringify(h));
  for (const env of [live, plain]) {
    const far = await (await fetch(`${env.url}/`, { headers: { 'x-forwarded-for': '203.0.113.5' } })).text();
    assert.equal(far, 'FlowShip cloud service\nok\n', 'no mode, no missing settings');
    const near = await (await fetch(`${env.url}/`)).text();
    assert.match(near, /^FlowShip cloud service \(Stripe (live|test) mode\)\./);
  }
});

test('the image: Node from .node-version, no build step, a non-root user, the database on a mounted folder', () => {
  const docker = readFileSync(join(cloud, 'Dockerfile'), 'utf8');
  const nodeVersion = readFileSync(join(cloud, '..', '..', '.node-version'), 'utf8').trim();
  assert.match(docker, new RegExp(`^ARG NODE_VERSION=${nodeVersion.replaceAll('.', '\\.')}$`, 'm'), 'the same Node as .node-version');
  assert.match(docker, /^FROM node:\$\{NODE_VERSION\}-slim$/m);
  assert.doesNotMatch(docker, /\b(npm|pnpm|yarn|npx)\b/, 'no packages and no build step');
  assert.match(docker, /^USER node$/m, 'the non-root user');
  const user = docker.indexOf('USER node');
  assert.ok(docker.indexOf('CMD ["node", "src/server.mjs"]') > user, 'the service runs as that user');
  assert.match(docker, /^VOLUME \/data$/m);
  assert.match(docker, /DATABASE_PATH=\/data\/cloud\.sqlite/);
  assert.match(docker, /HOST=0\.0\.0\.0/);
  assert.match(docker, /HEALTHCHECK[\s\S]*\/health/);
  const ignore = readFileSync(join(cloud, '.dockerignore'), 'utf8').split('\n');
  for (const entry of ['data', 'test', '.env', '.env.*', '*.sqlite']) assert.ok(ignore.includes(entry), `.dockerignore keeps out ${entry}`);
});

test('the image holds every file the service and the live setup command load', () => {
  const docker = readFileSync(join(cloud, 'Dockerfile'), 'utf8');
  const copied = [...docker.matchAll(/^COPY (.+) \.\/?\S*$/gm)].flatMap((m) => m[1].split(/\s+/));
  const inImage = (file) => copied.some((c) => file === join(cloud, c) || file.startsWith(`${join(cloud, c)}/`));
  const seen = new Set();
  const walk = (file) => {
    if (seen.has(file)) return;
    seen.add(file);
    assert.ok(inImage(file), `${file.slice(cloud.length + 1)} is loaded but not copied into the image`);
    const text = readFileSync(file, 'utf8');
    for (const m of text.matchAll(/^import [^'"]*['"](\.{1,2}\/[^'"]+)['"]/gm)) walk(resolve(dirname(file), m[1]));
  };
  for (const entry of ['src/server.mjs', 'scripts/stripe-live-setup.mjs', 'scripts/usage-report.mjs', 'scripts/grant.mjs']) walk(join(cloud, entry));
  // The price snapshot the service reads at start: the newest dated file in the pricing folder (meter.mjs, loadSnapshot).
  const snapshot = loadSnapshot(join(cloud, 'pricing')).file;
  assert.ok(existsSync(snapshot));
  assert.ok(inImage(snapshot), 'the pricing folder is in the image');
  // The Premium model ids (src/models.mjs reads brand.json next to the service in the image).
  assert.ok(inImage(join(cloud, 'brand.json')), 'brand.json is copied into the image');
});

// The owner's guides are kept on the owner's computer, in owner/ (not in the repository). Where the guide is
// present this compares it with the code; elsewhere there is no guide to compare.
const OWNER_STEPS_PAID = join(cloud, '..', '..', 'owner', 'flow-upgrade', 'owner-steps-paid.md');

test('the owner steps name exactly the key permissions, the events and the API version the code uses', { skip: existsSync(OWNER_STEPS_PAID) ? false : 'the owner guide is not on this computer' }, async () => {
  const { LIVE_CALLS, WEBHOOK_EVENTS, allowedCall, permissionsFor } = await import('../src/stripe.mjs');
  const { SETUP_CALLS } = await import('../scripts/stripe-live-setup.mjs');
  const doc = readFileSync(OWNER_STEPS_PAID, 'utf8');
  /** A section of the owner steps by its title, up to the next one. */
  // Found by its heading line, so a mention of the same words in the text above does not count.
  const section = (title) => {
    const at = doc.split('\n').findIndex((line) => line.startsWith('### ') && line.includes(title));
    assert.ok(at >= 0, `the owner steps have a section "${title}"`);
    const start = doc.split('\n').slice(0, at).join('\n').length;
    const end = doc.indexOf('\n### ', start + 1);
    return doc.slice(start, end < 0 ? undefined : end);
  };
  const l4 = section('The restricted live key');
  const table = [...l4.matchAll(/^\| ([A-Za-z ]+) \| (Read|Write) \|/gm)].map((m) => [m[1], m[2].toLowerCase()]);
  assert.deepEqual(table, permissionsFor([...LIVE_CALLS, ...SETUP_CALLS]), 'the permission table is what the code calls, nothing more');
  const l7 = section('The webhook endpoint and its signing secret');
  // The setup command makes the portal configuration and, given a secret file, the webhook endpoint itself
  // (so the old check that the endpoint step comes before the setup step no longer applies: there is no
  // dashboard step for the endpoint left to order).
  const setup = section('The setup command, once');
  for (const words of ['STRIPE_PORTAL_CONFIGURATION=bpc_', '--secret-file', 'the webhook endpoint above']) assert.ok(setup.includes(words), words);
  // The go-live command: a restricted live key from the clipboard, one yes, the provider key, the deploy.
  const goLive = section('The go-live command');
  for (const words of ['sh scripts/go-live.sh', '`rk_live_`', '`sk_live_`', 'a restricted key limits what a leak can do', 'Type `yes`', '`sk-or-v1-`', 'UPSTREAM_API_KEY', 'STRIPE_WEBHOOK_SECRET', '**Premium is open**']) assert.ok(goLive.includes(words), words);
  // After going live, the rights only the setup command needs can be lowered to Read: derived from the code.
  const service = new Map(permissionsFor(LIVE_CALLS));
  const lower = table.filter(([name, level]) => level === 'write' && service.get(name) !== 'write').map(([name]) => name);
  assert.deepEqual(lower, ['Prices', 'Products', 'Webhook Endpoints']);
  const rights = section("Lower the key's rights");
  for (const name of lower) assert.ok(rights.includes(`**${name}**`), name);
  assert.ok(rights.includes('to **Read**'));
  // Before you sell: the word "Unlimited", with the wait the calculation gives now.
  const { calculate } = await import('../src/pricing.mjs');
  const sell = section('Before you sell');
  for (const words of ['"Unlimited, paced after heavy use"', `about ${calculate().copy.waitStep} minutes`, 'take advice']) assert.ok(sell.includes(words), words);
  // Your own Premium: the grant runs from the owner's Mac against the store the service uses.
  assert.ok(section('Your own Premium').includes('node --env-file=.env.cloud-test services/cloud/scripts/grant.mjs --account acct_... --note "Owner account"'));
  assert.ok(!/Settings, Billing, Customer portal/.test(doc.slice(doc.indexOf('## Going live'))), 'no dashboard step for the portal');
  // Failed renewals: Smart Retries, the two emails, and cancel when all retries fail.
  const renewals = section('Failed renewals');
  for (const words of ['Smart Retries', 'failed card payments', "card holder's confirmation", 'If all retries for a payment fail, cancel the subscription', `${PLAN.pastDueGraceDays} days`]) assert.ok(renewals.includes(words), words);
  // Tax: Managed Payments, Stripe Tax, or neither, said plainly.
  const tax = section('who collects the tax');
  for (const words of ['STRIPE_MANAGED_PAYMENTS=yes', 'Settings, **Managed Payments**', 'LINK.COM*', 'STRIPE_AUTOMATIC_TAX=yes', 'No tax is collected', 'your responsibility']) assert.ok(tax.includes(words), words);
  const listed = l7.slice(l7.indexOf('Events, exactly'), l7.indexOf('\n', l7.indexOf('Events, exactly')));
  assert.deepEqual([...listed.matchAll(/`([a-z_.]+)`/g)].map((m) => m[1]), WEBHOOK_EVENTS);
  assert.ok(l7.includes(`API version: \`${STRIPE_API_VERSION}\``));
  // The Stripe CLI line of Part 1 forwards the same events (it once missed one).
  const cli = doc.match(/stripe listen --forward-to localhost:8787\/stripe\/webhook --events ([a-z_.,]+)/);
  assert.deepEqual(cli[1].split(','), WEBHOOK_EVENTS);
  assert.ok(l7.includes('`<PUBLIC_URL>/stripe/webhook`'));
  // The live client refuses every call outside its list, before it is sent.
  const client = stripeClient({ secretKey: 'sk_live_standin', apiBase: 'http://127.0.0.1:9', version: STRIPE_API_VERSION, mode: 'live' });
  for (const [m, p] of [['POST', '/v1/subscriptions'], ['POST', '/v1/payment_intents'], ['POST', '/v1/refunds'], ['GET', '/v1/events'], ['POST', '/v1/products']]) {
    assert.equal(allowedCall(LIVE_CALLS, m, p), false);
    await assert.rejects(() => client.request(m, p, {}), { code: 'call_not_allowed' }, `${m} ${p}`);
  }
});

test('every test file of the cloud service loads the network guard, and the guard refuses any address off this computer', async () => {
  const dir = dirname(fileURLToPath(import.meta.url));
  const { readdirSync } = await import('node:fs');
  const files = readdirSync(dir).filter((f) => f.endsWith('.test.mjs'));
  assert.ok(files.length >= 18, `${files.length} test files`);
  const loads = (text) => /^import (?:[^'"]* from )?'\.\/(guard|fakes)\.mjs';$/m.test(text);
  const missing = files.filter((f) => !loads(readFileSync(join(dir, f), 'utf8')));
  assert.deepEqual(missing, [], 'these test files do not load the guard');
  // fakes.mjs loads it before anything else.
  assert.match(readFileSync(join(dir, 'fakes.mjs'), 'utf8'), /^\/\/ The network guard first[^\n]*\nimport '\.\/guard\.mjs';$/m);
  assert.equal(globalThis.fetch.networkGuard, true);
  for (const address of ['https://api.stripe.com/v1/customers', 'https://oauth2.googleapis.com/token', 'https://openrouter.ai/api/v1/chat/completions', 'http://10.0.0.5/']) {
    await assert.rejects(() => fetch(address), /no network in tests/, address);
  }
});
