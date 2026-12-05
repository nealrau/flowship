#!/usr/bin/env node
// Check 8.7: the Premium flow against real Stripe test mode. TEST MODE ONLY:
// a live key, or STRIPE_LIVE=yes, is refused before anything is sent. Live
// mode is set up with stripe-live-setup.mjs, which never pays or subscribes.
//   STRIPE_SECRET_KEY=sk_test_... node services/cloud/scripts/stripe-test-mode.mjs
//   (or put the keys in .env and run: node --env-file=.env services/cloud/scripts/stripe-test-mode.mjs)
//
// Steps: finds or creates the Premium product and its monthly price (lookup
// key flowship_premium_monthly), opens a Checkout Session for a test account
// (the URL is printed: pay it with card 4242 4242 4242 4242 to see the hosted
// page), makes a test payment through the API with Stripe's test card
// pm_card_visa, delivers Stripe's own events for it to the service, checks
// that Premium is on, cancels, and checks that Premium is off.
//
// Webhooks: by default the script reads the events from Stripe's API and
// delivers them to the service signed with STRIPE_WEBHOOK_SECRET (or a local
// secret when unset). With --wait-webhook it instead waits for Stripe itself
// to deliver them, signed by Stripe: run in another terminal
//   stripe listen --forward-to localhost:8788/stripe/webhook
// and set STRIPE_WEBHOOK_SECRET to the secret it prints.

import { createServer } from 'node:http';
import { once } from 'node:events';
import { createHash, randomBytes } from 'node:crypto';
import { setTimeout as delay } from 'node:timers/promises';
import { loadConfig, isLiveStripeKey, isTestStripeKey, STRIPE_API_VERSION } from '../src/config.mjs';
import { openDb } from '../src/db.mjs';
import { loadSnapshot } from '../src/meter.mjs';
import { createService } from '../src/app.mjs';
import { stripeClient, signPayload } from '../src/stripe.mjs';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const waitWebhook = process.argv.includes('--wait-webhook');
const key = process.env.STRIPE_SECRET_KEY?.trim() ?? '';

if (isLiveStripeKey(key)) {
  console.error('Refused: STRIPE_SECRET_KEY is a live key. This script runs in Stripe test mode only.');
  process.exit(1);
}
if (process.env.STRIPE_LIVE?.trim() === 'yes') {
  console.error('Refused: STRIPE_LIVE=yes is set. This script runs in Stripe test mode only; it makes test payments.');
  process.exit(1);
}
if (!isTestStripeKey(key)) {
  console.error('Missing: STRIPE_SECRET_KEY, a Stripe test-mode secret key (starts with sk_test_).');
  console.error('Get it in the Stripe dashboard, test mode, Developers, API keys. Steps: docs/flow-upgrade/owner-steps-paid.md');
  if (waitWebhook && !process.env.STRIPE_WEBHOOK_SECRET) console.error('Missing for --wait-webhook: STRIPE_WEBHOOK_SECRET, printed by `stripe listen`.');
  process.exit(2);
}

const stripe = stripeClient({ secretKey: key, version: STRIPE_API_VERSION });
const results = [];
const step = (ok, what) => {
  results.push(ok);
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${what}`);
  return ok;
};

// 1. Product and price.
const LOOKUP = 'flowship_premium_monthly';
let price = (await stripe.request('GET', '/v1/prices', { lookup_keys: [LOOKUP], active: true, limit: 1 })).data?.[0];
if (!price) {
  const product = await stripe.request('POST', '/v1/products', { name: 'FlowShip Premium', description: 'FlowShip models for Agent and Flow, no key needed. Unlimited, paced after heavy use.' });
  price = await stripe.request('POST', '/v1/prices', { product: product.id, currency: 'usd', unit_amount: 1200, recurring: { interval: 'month' }, lookup_key: LOOKUP, nickname: 'Premium monthly' });
}
step(price.unit_amount === 1200 && price.recurring?.interval === 'month' && price.livemode === false, `Price ${price.id}: $12.00 a month, test mode. Set STRIPE_PRICE_ID=${price.id}`);

// 2. The service, in this process, with a throwaway database.
const secret = process.env.STRIPE_WEBHOOK_SECRET?.split(',')[0]?.trim() || `whsec_local_${randomBytes(12).toString('hex')}`;
const port = waitWebhook ? 8788 : 0;
const config = loadConfig({ ...process.env, STRIPE_PRICE_ID: price.id, STRIPE_WEBHOOK_SECRET: secret, SESSION_SECRET: process.env.SESSION_SECRET || randomBytes(16).toString('hex'), PORT: String(port || 8788), DATABASE_PATH: ':memory:' });
const db = openDb(':memory:');
const service = createService({ config, db, snapshot: loadSnapshot(join(here, '..', 'pricing')) });
const server = createServer(service.handler);
server.listen(port, '127.0.0.1');
await once(server, 'listening');
const base = `http://127.0.0.1:${server.address().port}`;

// A test account and session, made directly (Google sign-in is check 8.8).
const accountId = `acct_testmode_${randomBytes(6).toString('hex')}`;
db.insertAccount(accountId, createHash('sha256').update(accountId).digest('hex'), Date.now());
const token = randomBytes(32).toString('base64url');
db.insertSession(createHash('sha256').update(token).digest('hex'), accountId, 'app', Date.now(), Date.now() + 3600_000);
const auth = { authorization: `Bearer ${token}` };
const plan = async () => (await (await fetch(`${base}/account`, { headers: auth })).json()).plan;

try {
  // 3. Checkout Session.
  const started = Math.floor(Date.now() / 1000) - 5;
  const checkout = await (await fetch(`${base}/billing/checkout`, { method: 'POST', headers: auth })).json();
  step(typeof checkout.url === 'string' && checkout.url.startsWith('https://checkout.stripe.com/'), `Checkout Session opens: ${checkout.url ?? JSON.stringify(checkout)}`);
  const customer = db.accountById(accountId).stripe_customer;

  // 4. A test payment: Stripe's test card, a subscription on the Premium price.
  await stripe.request('POST', '/v1/payment_methods/pm_card_visa/attach', { customer });
  const card = (await stripe.request('GET', '/v1/payment_methods', { customer, type: 'card', limit: 1 })).data[0];
  await stripe.request('POST', `/v1/customers/${customer}`, { invoice_settings: { default_payment_method: card.id } });
  const sub = await stripe.request('POST', '/v1/subscriptions', { customer, items: [{ price: price.id }], metadata: { account: accountId } }, { idempotencyKey: `testmode-${accountId}` });
  step(sub.status === 'active' && sub.livemode === false, `Test payment: subscription ${sub.id} is ${sub.status}`);

  // 5. Webhook.
  const deliver = async (types) => {
    if (waitWebhook) {
      for (let i = 0; i < 60 && (await plan()) !== types.expect; i++) await delay(1000);
      return;
    }
    for (let i = 0; i < 20; i++) {
      const events = (await stripe.request('GET', '/v1/events', { created: { gte: started }, types: types.list, limit: 100 })).data.filter((e) => JSON.stringify(e.data?.object ?? {}).includes(sub.id));
      if (events.length) {
        for (const e of events.reverse()) {
          const payload = JSON.stringify(e);
          await fetch(`${base}/stripe/webhook`, { method: 'POST', headers: { 'stripe-signature': signPayload(payload, secret) }, body: payload });
        }
        return;
      }
      await delay(1500);
    }
  };
  await deliver({ list: ['customer.subscription.created', 'invoice.paid'], expect: 'premium' });
  step((await plan()) === 'premium', `Webhook ${waitWebhook ? '(signed by Stripe)' : '(Stripe’s events, signed here)'} turns Premium on`);

  // 6. Cancel, and Premium goes away.
  await stripe.request('DELETE', `/v1/subscriptions/${sub.id}`, {});
  await deliver({ list: ['customer.subscription.deleted'], expect: 'free' });
  step((await plan()) === 'free', 'Canceling the subscription turns Premium off');
} finally {
  server.close();
  db.close();
}

const ok = results.every(Boolean);
console.log(ok ? '\nStripe test mode: the Premium flow works.' : '\nStripe test mode: something failed (see above).');
process.exit(ok ? 0 : 1);
