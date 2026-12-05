// Checks 8.10 and 8.13, the live setup command (scripts/stripe-live-setup.mjs),
// against the live-mode Stripe stand-in: after one "yes" it creates the
// Premium product with its tax code, the $12.00 monthly price with tax added on
// top, and the customer portal configuration (invoices, card update, cancel at
// the end of the period); it sets the tax code on a product that lacks it,
// puts a changed portal back, names a price it must not replace, checks the
// webhook endpoint, prints STRIPE_PRICE_ID and STRIPE_PORTAL_CONFIGURATION and
// what is missing, never calls anything but SETUP_CALLS (no customer,
// subscription or charge), and never prints a key. No real key is used and
// nothing reaches Stripe.
//   node --test services/cloud/test/setup.test.mjs

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { LIVE_PUBLIC_URL, LIVE_SITE_URL, NO_NETWORK, fakeClock, fakeStripe } from './fakes.mjs';
import { DEFAULT_PRODUCT_TAX_CODE, STRIPE_API_VERSION } from '../src/config.mjs';
import { WEBHOOK_EVENTS, stripeClient } from '../src/stripe.mjs';
import { LOOKUP_KEY, PRODUCT_NAME, SETUP_CALLS, liveSetup, runSetup, setupClient } from '../scripts/stripe-live-setup.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const script = join(here, '..', 'scripts', 'stripe-live-setup.mjs');
const TARGET = `${LIVE_PUBLIC_URL}/stripe/webhook`;

/** A fresh live-mode Stripe stand-in for one test, closed after it. */
async function withStripe(fn) {
  const stripe = await fakeStripe({ clock: fakeClock(), mode: 'live' });
  try {
    await fn(stripe);
  } finally {
    await stripe.close();
  }
}
const clientFor = (stripe) => stripeClient({ secretKey: stripe.secretKey, apiBase: stripe.url, version: STRIPE_API_VERSION, mode: 'live', calls: SETUP_CALLS });
const setup = (stripe, answer, taxCode) => {
  const asked = [];
  return liveSetup({ client: clientFor(stripe), publicUrl: LIVE_PUBLIC_URL, siteUrl: LIVE_SITE_URL, taxCode, ask: async (q) => (asked.push(q), answer) }).then((r) => ({ ...r, asked }));
};
const writes = (stripe) => stripe.requests.filter((r) => r.method === 'POST');

test('without "yes" nothing is created or changed, and what is missing is named', () =>
  withStripe(async (stripe) => {
    const r = await setup(stripe, 'no');
    assert.deepEqual(r.asked, ['Type yes to go on: '], 'one question for everything');
    assert.equal(r.priceId, null);
    assert.equal(r.portalConfiguration, null);
    assert.deepEqual(writes(stripe), [], 'no write at all');
    const line = r.missing.find((m) => m.startsWith('Nothing was created or changed because the answer was not yes'));
    assert.ok(line, JSON.stringify(r.missing));
    for (const part of ['monthly price, tax added on top', `the product "${PRODUCT_NAME}" with tax code ${DEFAULT_PRODUCT_TAX_CODE}`, 'the customer portal configuration']) assert.ok(line.includes(part), part);
  }));

test('after "yes": the product with its tax code, the $12.00 price with tax on top, and the portal configuration, once', () =>
  withStripe(async (stripe) => {
    const r = await setup(stripe, 'yes');
    const [product] = [...stripe.products.values()];
    assert.equal(product.name, PRODUCT_NAME);
    assert.equal(product.tax_code, DEFAULT_PRODUCT_TAX_CODE, 'txcd_10103000: SaaS for personal use');
    const [price] = [...stripe.prices.values()];
    assert.equal(r.priceId, price.id);
    assert.deepEqual(
      { currency: price.currency, unit_amount: price.unit_amount, interval: price.recurring.interval, count: price.recurring.interval_count, lookup: price.lookup_key, product: price.product, tax: price.tax_behavior },
      { currency: 'usd', unit_amount: 1200, interval: 'month', count: 1, lookup: LOOKUP_KEY, product: product.id, tax: 'exclusive' },
    );
    const priceCall = stripe.requests.find((x) => x.method === 'POST' && x.path === '/v1/prices');
    assert.equal(priceCall.form.transfer_lookup_key, 'true', 'a new price may take over the lookup key from an archived one');
    const [portal] = stripe.portalConfigurations;
    assert.equal(r.portalConfiguration, portal.id);
    assert.deepEqual(portal.features, {
      invoice_history: { enabled: true },
      payment_method_update: { enabled: true },
      subscription_cancel: { enabled: true, mode: 'at_period_end', proration_behavior: 'none' },
      customer_update: { enabled: false },
      subscription_update: { enabled: false },
    });
    assert.equal(portal.default_return_url, `${LIVE_SITE_URL}/#pricing`);
    assert.ok(writes(stripe).every((w) => w.idempotencyKey || /^\/v1\/(products|billing_portal\/configurations)\/./.test(w.path)), 'every create is idempotent');
    assert.ok(stripe.requests.every((w) => w.version === STRIPE_API_VERSION));
    // Run again: everything is found, nothing is asked or made.
    const again = await setup(stripe, 'yes');
    assert.deepEqual(again.asked, []);
    assert.deepEqual(again.created, []);
    assert.equal(again.priceId, price.id);
    assert.equal(again.portalConfiguration, portal.id);
    assert.equal(stripe.prices.size, 1);
    assert.equal(stripe.portalConfigurations.length, 1);
  }));

test('a product without the tax code gets it, and a changed portal is put back, after "yes"', () =>
  withStripe(async (stripe) => {
    await setup(stripe, 'yes');
    const [product] = [...stripe.products.values()];
    product.tax_code = null;
    const [portal] = stripe.portalConfigurations;
    portal.features.subscription_cancel.mode = 'immediately';
    const r = await setup(stripe, 'yes', 'txcd_10103001');
    assert.equal(product.tax_code, 'txcd_10103001', 'STRIPE_PRODUCT_TAX_CODE is the one set');
    assert.equal(portal.features.subscription_cancel.mode, 'at_period_end');
    assert.ok(r.created.some((c) => c.startsWith('tax code on')));
    assert.ok(r.created.some((c) => c.endsWith('updated')));
    assert.equal(stripe.products.size, 1, 'no second product');
    assert.equal(stripe.portalConfigurations.length, 1, 'no second configuration');
  }));

test('a price under the lookup key that is not $12.00 with tax on top is named, never replaced', () =>
  withStripe(async (stripe) => {
    stripe.products.set('prod_old', { id: 'prod_old', object: 'product', livemode: true, active: true, name: PRODUCT_NAME, tax_code: DEFAULT_PRODUCT_TAX_CODE, metadata: { flowship: 'premium' } });
    stripe.prices.set('price_inclusive', { id: 'price_inclusive', object: 'price', livemode: true, active: true, product: 'prod_old', currency: 'usd', unit_amount: 1200, recurring: { interval: 'month', interval_count: 1 }, lookup_key: LOOKUP_KEY, tax_behavior: 'inclusive' });
    const r = await setup(stripe, 'yes');
    assert.equal(r.priceId, null);
    assert.ok(r.missing.some((m) => m.startsWith('The price price_inclusive does not add tax on top (its tax behavior is inclusive)')), JSON.stringify(r.missing));
    assert.equal(stripe.prices.size, 1, 'no new price while the wrong one is active');
  }));

test('the webhook endpoint: each gap is named, and none when all is right', () =>
  withStripe(async (stripe) => {
    let r = await setup(stripe, 'yes');
    assert.ok(r.missing.some((m) => m.startsWith(`A webhook endpoint at ${TARGET}, API version ${STRIPE_API_VERSION}, with these events: ${WEBHOOK_EVENTS.join(', ')}.`)));
    stripe.addWebhookEndpoint({ url: TARGET, events: WEBHOOK_EVENTS.slice(3), apiVersion: '2024-06-20' });
    r = await setup(stripe, 'yes');
    assert.ok(r.missing.some((m) => m.includes(`lacks these events: ${WEBHOOK_EVENTS.slice(0, 3).join(', ')}`)), 'checkout.session.async_payment_failed among them');
    assert.ok(r.missing.some((m) => m.includes(`uses API version 2024-06-20; it must be ${STRIPE_API_VERSION}`)));
    stripe.webhookEndpoints.length = 0;
    stripe.addWebhookEndpoint({ url: `${LIVE_PUBLIC_URL}/elsewhere`, events: ['*'] });
    stripe.addWebhookEndpoint({ url: TARGET, events: WEBHOOK_EVENTS });
    r = await setup(stripe, 'yes');
    assert.deepEqual(r.missing, [], 'nothing is missing');
  }));

test('it calls only its own Stripe calls: never a customer, a subscription, a charge or a checkout', () =>
  withStripe(async (stripe) => {
    stripe.addWebhookEndpoint({ url: TARGET, events: WEBHOOK_EVENTS });
    await setup(stripe, 'yes');
    const [product] = [...stripe.products.values()];
    product.tax_code = null;
    stripe.portalConfigurations[0].features.invoice_history.enabled = false;
    await setup(stripe, 'yes');
    for (const r of stripe.requests) assert.ok(SETUP_CALLS.some(([m, p]) => m === r.method && new RegExp(`^${p.replace(/:id/g, '[^/]+')}$`).test(r.path)), `${r.method} ${r.path}`);
    const s = setupClient(clientFor(stripe));
    for (const [m, p] of [['POST', '/v1/customers'], ['POST', '/v1/subscriptions'], ['POST', '/v1/checkout/sessions'], ['POST', '/v1/payment_intents'], ['POST', '/v1/charges'], ['DELETE', '/v1/subscriptions/sub_1'], ['POST', '/v1/billing_portal/sessions']]) {
      assert.throws(() => s.request(m, p, {}), /never calls/, `${m} ${p}`);
    }
  }));

const LIVE_ENV = (stripe) => ({ STRIPE_SECRET_KEY: stripe.secretKey, STRIPE_LIVE: 'yes', PUBLIC_URL: LIVE_PUBLIC_URL, SITE_URL: LIVE_SITE_URL });

/** The command in this process, with the stand-in's address passed as a parameter (the command refuses it as a setting). */
async function runHere(stripe, env, answer = '', apiBase = stripe.url) {
  let stdout = '';
  let stderr = '';
  const code = await runSetup({ env, apiBase, ask: async (q) => ((stdout += q), answer), out: (line) => (stdout += `${line}\n`), err: (line) => (stderr += `${line}\n`) });
  return { code, stdout, stderr };
}

test('as a command: prints both ids and what is missing, never a key, and exits 0 when nothing is missing', () =>
  withStripe(async (stripe) => {
    stripe.addWebhookEndpoint({ url: TARGET, events: WEBHOOK_EVENTS });
    const r = await runHere(stripe, LIVE_ENV(stripe), 'yes');
    assert.equal(r.code, 0, r.stderr + r.stdout);
    const [price] = [...stripe.prices.values()];
    assert.match(r.stdout, new RegExp(`^STRIPE_PRICE_ID=${price.id}$`, 'm'));
    assert.match(r.stdout, new RegExp(`^STRIPE_PORTAL_CONFIGURATION=${stripe.portalConfigurations[0].id}$`, 'm'));
    assert.match(r.stdout, /Nothing is missing on Stripe’s side\./);
    assert.ok(!(r.stdout + r.stderr).includes(stripe.secretKey), 'the key is never printed');
    stripe.webhookEndpoints.length = 0;
    const gap = await runHere(stripe, LIVE_ENV(stripe));
    assert.equal(gap.code, 3);
    assert.match(gap.stdout, /^Still missing:\n- A webhook endpoint at /m);
  }));

/** Runs the command as the owner would, with fetch blocked off this computer, feeding `input`. */
function run(env, input = '') {
  return new Promise((resolve, reject) => {
    const child = spawn(process.execPath, ['--import', NO_NETWORK, script], { env: { PATH: process.env.PATH, ...env }, stdio: ['pipe', 'pipe', 'pipe'] });
    let stdout = '';
    let stderr = '';
    child.stdout.on('data', (d) => (stdout += d));
    child.stderr.on('data', (d) => (stderr += d));
    const timer = setTimeout(() => {
      child.kill();
      reject(new Error('the setup command did not finish within 20 s'));
    }, 20_000);
    child.on('close', (code) => {
      clearTimeout(timer);
      resolve({ code, stdout, stderr });
    });
    child.stdin.end(input);
  });
}

test('as a command: it stops before calling Stripe without the live key, STRIPE_LIVE=yes, public https addresses, or with STRIPE_API_BASE', () =>
  withStripe(async (stripe) => {
    for (const [env, word] of [
      [{ ...LIVE_ENV(stripe), STRIPE_LIVE: '' }, 'STRIPE_LIVE=yes'],
      [{ ...LIVE_ENV(stripe), STRIPE_SECRET_KEY: 'sk_test_standin' }, 'STRIPE_SECRET_KEY, a live key'],
      [{ ...LIVE_ENV(stripe), PUBLIC_URL: 'http://127.0.0.1:8787' }, 'PUBLIC_URL, the service’s public https address'],
      [{ ...LIVE_ENV(stripe), SITE_URL: '' }, 'SITE_URL, the site’s public https address'],
      [{ ...LIVE_ENV(stripe), STRIPE_API_BASE: 'https://stripe.example.com' }, 'STRIPE_API_BASE unset'],
      // Not even a stand-in on this computer: the key goes to Stripe only.
      [{ ...LIVE_ENV(stripe), STRIPE_API_BASE: stripe.url }, 'STRIPE_API_BASE unset'],
    ]) {
      const r = await run(env);
      assert.equal(r.code, 2, JSON.stringify(env));
      assert.match(r.stderr, /^Stopped before calling Stripe\. Missing: .+\.\n$/);
      assert.ok(r.stderr.includes(word), r.stderr);
    }
    assert.equal(stripe.requests.length, 0, 'no Stripe request');
  }));

test('as a command: a Stripe that answers in test mode is refused', () =>
  withStripe(async (stripe) => {
    const testMode = await fakeStripe({ clock: fakeClock(), mode: 'test', secretKey: stripe.secretKey });
    // A test-mode price under the lookup key: an answer that names its mode (an empty list names none).
    testMode.prices.set('price_test_1', { id: 'price_test_1', object: 'price', livemode: false, active: true, currency: 'usd', unit_amount: 1200, recurring: { interval: 'month', interval_count: 1 }, lookup_key: LOOKUP_KEY, tax_behavior: 'exclusive' });
    try {
      const r = await runHere(stripe, LIVE_ENV(stripe), '', testMode.url);
      assert.equal(r.code, 1);
      assert.match(r.stderr, /it answered in test mode; use the live key/);
      assert.equal(testMode.requests.filter((x) => x.method === 'POST').length, 0, 'nothing was created');
    } finally {
      await testMode.close();
    }
  }));

test('with --secret-file, a missing webhook endpoint is created under the same one "yes"; its secret goes only to a new 0600 file', () =>
  withStripe(async (stripe) => {
    const { mkdtempSync, readFileSync, statSync, writeFileSync, rmSync } = await import('node:fs');
    const { tmpdir } = await import('node:os');
    const dir = mkdtempSync(join(tmpdir(), 'flowship-secret-'));
    try {
      const file = join(dir, 'webhook-secret');
      let stdout = '';
      const code = await runSetup({ env: LIVE_ENV(stripe), argv: ['--secret-file', file], apiBase: stripe.url, ask: async (q) => ((stdout += q), 'yes'), out: (l) => (stdout += `${l}\n`), err: (l) => (stdout += `${l}\n`) });
      assert.equal(code, 0, stdout);
      assert.equal(stdout.match(/Type yes to go on/g).length, 1, 'one question for everything');
      assert.equal(stripe.webhookEndpoints.length, 1);
      const [made] = stripe.webhookEndpoints;
      assert.deepEqual({ url: made.url, events: made.enabled_events, version: made.api_version, meta: made.metadata.flowship }, { url: TARGET, events: WEBHOOK_EVENTS, version: STRIPE_API_VERSION, meta: 'premium' });
      const secret = stripe.webhookSecrets.get(made.id);
      assert.equal(readFileSync(file, 'utf8'), `${secret}\n`);
      assert.equal(statSync(file).mode & 0o777, 0o600, 'only this user can read it');
      assert.ok(!stdout.includes(secret), 'the secret is never printed');
      assert.match(stdout, /Wrote its signing secret to .+ \(not shown\)\./);
      // A second run finds the endpoint: nothing is made, nothing is written.
      const again = await runSetup({ env: LIVE_ENV(stripe), argv: ['--secret-file', join(dir, 'second')], apiBase: stripe.url, ask: async () => 'yes', out: () => {}, err: () => {} });
      assert.equal(again, 0);
      assert.equal(stripe.webhookEndpoints.length, 1);
      assert.throws(() => statSync(join(dir, 'second')), /ENOENT/);
      // A file that exists already is never overwritten, and no endpoint is made for it.
      stripe.webhookEndpoints.length = 0;
      writeFileSync(join(dir, 'taken'), 'keep me');
      let said = '';
      const refused = await runSetup({ env: LIVE_ENV(stripe), argv: ['--secret-file', join(dir, 'taken')], apiBase: stripe.url, ask: async () => 'yes', out: (l) => (said += `${l}\n`), err: (l) => (said += `${l}\n`) });
      assert.equal(refused, 3);
      assert.match(said, /The secret file .+taken exists already\./);
      assert.equal(readFileSync(join(dir, 'taken'), 'utf8'), 'keep me');
      assert.equal(stripe.webhookEndpoints.length, 0);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  }));

test('without --secret-file, or without "yes", no webhook endpoint is made and it is named as missing', () =>
  withStripe(async (stripe) => {
    const r = await setup(stripe, 'yes');
    assert.equal(stripe.webhookEndpoints.length, 0);
    assert.ok(r.missing.some((m) => m.includes('Run this with --secret-file <path> to create it')));
    const { mkdtempSync, rmSync, existsSync } = await import('node:fs');
    const { tmpdir } = await import('node:os');
    const dir = mkdtempSync(join(tmpdir(), 'flowship-secret-'));
    try {
      const no = await liveSetup({ client: clientFor(stripe), publicUrl: LIVE_PUBLIC_URL, siteUrl: LIVE_SITE_URL, ask: async () => 'no', secretFile: join(dir, 's') });
      assert.equal(stripe.webhookEndpoints.length, 0);
      assert.ok(!existsSync(join(dir, 's')));
      assert.ok(no.missing.some((m) => m.startsWith('Nothing was created or changed because the answer was not yes') && m.includes('the webhook endpoint at')));
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  }));
