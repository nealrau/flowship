// Check 8.13: how a Premium checkout handles tax, in test mode and in live
// mode, against the Stripe stand-in. Every session is Stripe-hosted Checkout
// in subscription mode with flexible billing. STRIPE_MANAGED_PAYMENTS=yes
// makes Stripe the seller of record (managed_payments[enabled], and nothing
// Managed Payments does not support); STRIPE_AUTOMATIC_TAX=yes uses Stripe Tax
// on the owner's registrations; with neither, no tax is collected. Both at
// once, or a value other than yes or no, stops the service at start. With
// Managed Payments no customer is made up front: the session names the account,
// and the customer Checkout makes is attached when the purchase completes; a
// second checkout reuses it, and an account never keeps two paid plans.
//   node --test services/cloud/test/tax.test.mjs

import { test, describe, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { startAll, appSignIn, authed, deliver } from './fakes.mjs';
import { loadConfig } from '../src/config.mjs';
import { MANAGED_PAYMENTS_UNSUPPORTED, checkoutParams } from '../src/stripe.mjs';

/** Every parameter a checkout session sends with no tax setting, form-encoded as Stripe gets it. */
const BASE_KEYS = [
  'mode',
  'customer',
  'client_reference_id',
  'line_items[0][price]',
  'line_items[0][quantity]',
  'success_url',
  'cancel_url',
  'metadata[account]',
  'subscription_data[metadata][account]',
  'subscription_data[billing_mode][type]',
];
const CASES = {
  // No customer up front: Checkout makes it, and the session expires in 40 minutes (so the service can find it again).
  'Managed Payments': { env: { STRIPE_MANAGED_PAYMENTS: 'yes' }, keys: [...BASE_KEYS.filter((k) => k !== 'customer'), 'managed_payments[enabled]', 'expires_at'] },
  'Stripe Tax': { env: { STRIPE_AUTOMATIC_TAX: 'yes' }, keys: [...BASE_KEYS, 'automatic_tax[enabled]', 'customer_update[address]'] },
  'no tax setting': { env: { STRIPE_MANAGED_PAYMENTS: 'no', STRIPE_AUTOMATIC_TAX: 'no' }, keys: BASE_KEYS },
};

for (const mode of ['test', 'live']) {
  for (const [name, { env: extra, keys }] of Object.entries(CASES)) {
    describe(`a checkout with ${name}, Stripe ${mode} mode`, () => {
      let env;
      before(async () => {
        env = await startAll(extra, { mode });
      });
      after(async () => env.close());

      test('sends exactly these parameters', async () => {
        const { token } = await appSignIn(env, { sub: `tax-${mode}-${name}` });
        const res = await fetch(`${env.url}/billing/checkout`, { method: 'POST', headers: authed(token) });
        assert.equal(res.status, 200, await res.text());
        const call = env.stripe.requests.findLast((r) => r.method === 'POST' && r.path === '/v1/checkout/sessions');
        assert.deepEqual(Object.keys(call.form).sort(), [...keys].sort());
        assert.equal(call.form.mode, 'subscription');
        assert.equal(call.form['subscription_data[billing_mode][type]'], 'flexible');
        assert.equal(call.form['line_items[0][price]'], env.config.stripe.priceId);
        const customers = env.stripe.requests.filter((r) => r.method === 'POST' && r.path === '/v1/customers').length;
        if (name === 'Managed Payments') {
          assert.equal(customers, 0, 'no customer is made up front');
          assert.equal(Number(call.form.expires_at) - Math.floor(env.clock.now() / 1000), 40 * 60);
          assert.equal(call.form['managed_payments[enabled]'], 'true');
          // Nothing Managed Payments does not support.
          for (const k of MANAGED_PAYMENTS_UNSUPPORTED) assert.ok(!Object.keys(call.form).some((f) => f.startsWith(k.replace(/\.(\w+)/g, '[$1]'))), k);
        }
        // Without Managed Payments nothing changes: the customer is made first and named in the session.
        else assert.equal(customers, 1);
        if (name === 'Stripe Tax') {
          assert.equal(call.form['automatic_tax[enabled]'], 'true');
          assert.equal(call.form['customer_update[address]'], 'auto', 'Stripe Tax needs the address Checkout collects');
        }
      });
    });
  }
}

for (const mode of ['test', 'live']) {
  describe(`Managed Payments without a customer up front, Stripe ${mode} mode`, () => {
    let env;
    before(async () => {
      env = await startAll({ STRIPE_MANAGED_PAYMENTS: 'yes' }, { mode });
    });
    after(async () => env.close());
    const ts = () => Math.floor(env.clock.now() / 1000);
    const send = (event) => deliver(env.url, event, env.webhookSecret, { timestamp: ts() });
    const checkout = async (token) => {
      const res = await fetch(`${env.url}/billing/checkout`, { method: 'POST', headers: authed(token) });
      return { status: res.status, body: await res.json() };
    };
    const account = async (token) => (await fetch(`${env.url}/account`, { headers: { authorization: `Bearer ${token}` } })).json();
    const sessionsMade = () => env.stripe.requests.filter((r) => r.method === 'POST' && r.path === '/v1/checkout/sessions');
    const customersMade = () => env.stripe.requests.filter((r) => r.method === 'POST' && r.path === '/v1/customers').length;
    const customerOf = async (token) => (await env.store.accountById((await account(token)).account)).stripe_customer;

    test('two checkouts at once make one session, which names the account and no customer', async () => {
      const { token } = await appSignIn(env, { sub: `mp-tabs-${mode}` });
      // Other accounts' open sessions: finding this account's one has to page through them.
      env.stripe.otherSessions(130);
      const made = sessionsMade().length;
      const [a, b] = await Promise.all([checkout(token), checkout(token)]);
      assert.equal(a.status, 200, JSON.stringify(a.body));
      assert.equal(b.status, 200, JSON.stringify(b.body));
      assert.equal(a.body.url, b.body.url, 'the second tab gets the same session');
      assert.equal(sessionsMade().length, made + 1);
      const form = sessionsMade().at(-1).form;
      assert.equal(form.customer, undefined);
      assert.equal(form.client_reference_id, (await account(token)).account);
      assert.equal(form['metadata[account]'], form.client_reference_id);
      assert.equal(customersMade(), 0);
    });

    test('the completed purchase attaches its customer and turns Premium on; the next checkout reuses that customer', async () => {
      const { token } = await appSignIn(env, { sub: `mp-buyer-${mode}` });
      const { body } = await checkout(token);
      const events = env.stripe.completeCheckout(body.url.split('/').pop());
      const customer = events[0].data.object.customer;
      for (const e of events) assert.equal((await send(e)).status, 200);
      assert.equal((await account(token)).plan, 'premium');
      assert.equal(await customerOf(token), customer, 'the session\u2019s customer is the account\u2019s now');
      const again = await checkout(token);
      assert.equal(again.status, 409);
      assert.equal(again.body.error.code, 'already_premium');
      // The plan ends; a new purchase names the same customer, and none is made.
      await send(env.stripe.setStatus(events[1].data.object.id, 'canceled'));
      const made = customersMade();
      const next = await checkout(token);
      assert.equal(next.status, 200, JSON.stringify(next.body));
      assert.equal(sessionsMade().at(-1).form.customer, customer);
      assert.equal(sessionsMade().at(-1).form.expires_at, undefined);
      assert.equal(customersMade(), made);
    });

    test('a purchase whose events never arrived is found at the next checkout: Premium, and no second plan', async () => {
      const { token } = await appSignIn(env, { sub: `mp-lost-${mode}` });
      const { body } = await checkout(token);
      const events = env.stripe.completeCheckout(body.url.split('/').pop());
      const made = sessionsMade().length;
      const again = await checkout(token);
      assert.equal(again.status, 409, JSON.stringify(again.body));
      assert.equal(again.body.error.code, 'already_premium');
      assert.equal(sessionsMade().length, made, 'no second session');
      assert.equal(await customerOf(token), events[0].data.object.customer);
      assert.equal((await account(token)).plan, 'premium');
    });

    test('a purchase whose events never arrived shows at the next /account, searched at most once a minute', async () => {
      const { token } = await appSignIn(env, { sub: `mp-account-${mode}` });
      const { body } = await checkout(token);
      const events = env.stripe.completeCheckout(body.url.split('/').pop());
      const lists = () => env.stripe.requests.filter((r) => r.method === 'GET' && r.path === '/v1/checkout/sessions').length;
      const before = lists();
      const a = await account(token);
      assert.equal(a.plan, 'premium', JSON.stringify(a));
      assert.equal(await customerOf(token), events[0].data.object.customer);
      assert.ok(lists() > before, 'the completed sessions were searched');
      // A free account that bought nothing: searched once, then not again within the minute.
      const { token: other } = await appSignIn(env, { sub: `mp-nothing-${mode}` });
      env.clock.advance(61_000);
      const start = lists();
      await account(other);
      const once = lists();
      assert.ok(once > start);
      await account(other);
      assert.equal(lists(), once, 'not again within the minute');
    });

    test('two purchases that both completed: the second plan is ended at once, Premium stays, and the log asks for a refund', async () => {
      const { token } = await appSignIn(env, { sub: `mp-twice-${mode}` });
      const first = await checkout(token);
      // A second session for the same account that the service did not see (made elsewhere, or past the search).
      const id = (await account(token)).account;
      const other = await (await fetch(`${env.stripe.url}/v1/checkout/sessions`, {
        method: 'POST',
        headers: { authorization: `Bearer ${env.stripe.secretKey}`, 'stripe-version': env.config.stripe.version, 'content-type': 'application/x-www-form-urlencoded' },
        body: new URLSearchParams({ mode: 'subscription', 'line_items[0][price]': env.config.stripe.priceId, client_reference_id: id, 'metadata[account]': id, 'subscription_data[metadata][account]': id }).toString(),
      })).json();
      const a = env.stripe.completeCheckout(first.body.url.split('/').pop());
      for (const e of a) await send(e);
      const b = env.stripe.completeCheckout(other.id);
      const logged = env.logs.length;
      for (const e of b) assert.equal((await send(e)).status, 200);
      assert.ok(env.stripe.canceled.includes(b[1].data.object.id), 'the second plan was ended so it never bills again');
      assert.ok(!env.stripe.canceled.includes(a[1].data.object.id));
      assert.equal(await customerOf(token), a[0].data.object.customer, 'the account keeps its first customer');
      assert.equal((await account(token)).plan, 'premium');
      assert.ok(env.logs.slice(logged).some((l) => l.includes(`refund the payment of ${b[1].data.object.id}`)), env.logs.slice(logged).join('\n'));
    });
  });
}

test('Managed Payments and Stripe Tax together, or a value other than yes or no, stop the service at start', () => {
  assert.throws(() => loadConfig({ STRIPE_MANAGED_PAYMENTS: 'yes', STRIPE_AUTOMATIC_TAX: 'yes' }), {
    message: 'Refused to start: STRIPE_MANAGED_PAYMENTS=yes and STRIPE_AUTOMATIC_TAX=yes are both set. With Managed Payments Stripe collects the tax; remove STRIPE_AUTOMATIC_TAX.',
  });
  for (const name of ['STRIPE_MANAGED_PAYMENTS', 'STRIPE_AUTOMATIC_TAX']) {
    for (const value of ['true', 'on', 'YES', '1']) assert.throws(() => loadConfig({ [name]: value }), { message: `Refused to start: ${name} must be yes or no.` }, `${name}=${value}`);
  }
  const off = loadConfig({});
  assert.equal(off.stripe.managedPayments, false, 'off by default: a session with it fails until the owner activated it');
  assert.equal(off.stripe.automaticTax, false);
  assert.equal(off.stripe.productTaxCode, 'txcd_10103000');
  assert.equal(loadConfig({ STRIPE_PRODUCT_TAX_CODE: 'txcd_10103001' }).stripe.productTaxCode, 'txcd_10103001');
});

test('the session parameters, as one function: the same base for every case', () => {
  const stripe = { priceId: 'price_x', managedPayments: false, automaticTax: false };
  const base = checkoutParams(stripe, { account: 'acct_1', customer: 'cus_1', siteUrl: 'https://flowship.example' });
  assert.deepEqual(base, {
    mode: 'subscription',
    customer: 'cus_1',
    client_reference_id: 'acct_1',
    line_items: [{ price: 'price_x', quantity: 1 }],
    success_url: 'https://flowship.example/?premium=welcome#pricing',
    cancel_url: 'https://flowship.example/#pricing',
    metadata: { account: 'acct_1' },
    subscription_data: { metadata: { account: 'acct_1' }, billing_mode: { type: 'flexible' } },
  });
  assert.deepEqual(checkoutParams({ ...stripe, managedPayments: true }, { account: 'acct_1', customer: 'cus_1', siteUrl: 'https://flowship.example' }), { ...base, managed_payments: { enabled: true } });
  assert.deepEqual(checkoutParams({ ...stripe, automaticTax: true }, { account: 'acct_1', customer: 'cus_1', siteUrl: 'https://flowship.example' }), { ...base, automatic_tax: { enabled: true }, customer_update: { address: 'auto' } });
  // Managed Payments with no customer yet: none is named, and the session expires when asked.
  const { customer, ...noCustomer } = base;
  assert.deepEqual(checkoutParams({ ...stripe, managedPayments: true }, { account: 'acct_1', siteUrl: 'https://flowship.example', expiresAt: 1_700_002_400 }), { ...noCustomer, managed_payments: { enabled: true }, expires_at: 1_700_002_400 });
});

test('a checkout is refused unless Premium can be served: billing and the model provider both set (and the site\u2019s Get Premium follows /health)', async () => {
  for (const mode of ['test', 'live']) {
    const env = await startAll({ UPSTREAM_API_KEY: '' }, { mode });
    try {
      const { token } = await appSignIn(env, { sub: `not-ready-${mode}` });
      const res = await fetch(`${env.url}/billing/checkout`, { method: 'POST', headers: authed(token) });
      assert.equal(res.status, 503);
      const { error } = await res.json();
      assert.equal(error.code, 'premium_not_ready');
      assert.equal(error.message, 'Premium cannot be bought yet: the service is not fully set up. Try again later.');
      assert.equal(env.stripe.requests.filter((r) => r.method === 'POST').length, 0, 'nothing was made in Stripe');
      assert.equal((await (await fetch(`${env.url}/health`)).json()).premium, false, 'the site hides Get Premium');
    } finally {
      await env.close();
    }
  }
});

