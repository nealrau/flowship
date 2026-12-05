// Check 8.1 (and, run in live mode too, check 8.10): Checkout, verified
// webhooks and the subscription life cycle set and remove Premium, against a
// local Stripe stand-in. The whole suite runs four times: in Stripe test mode
// and in live mode as production runs it (STRIPE_LIVE=yes, a live stand-in key,
// a public https address), each with the SQLite store and with the remote store
// through a local stand-in of the database's door. Nothing reaches Stripe.
//   node --test services/cloud/test/billing.test.mjs

import { test, describe, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { startAll, appSignIn, deliver, authed } from './fakes.mjs';
import { STRIPE_API_VERSION } from '../src/config.mjs';
import { stripeClient, verifyWebhook, signPayload } from '../src/stripe.mjs';
import { PLAN } from '../src/plan.mjs';
import { readFileSync } from 'node:fs';
import { premiumIds } from '../src/models.mjs';

const DAY = 86_400_000;

for (const [mode, storage] of [['test', 'sqlite'], ['live', 'sqlite'], ['test', 'remote'], ['live', 'remote']]) describe(`billing in Stripe ${mode} mode, the ${storage} store`, () => {
let env;
before(async () => {
  env = await startAll({ STRIPE_WEBHOOK_SECRET: `${mode === 'live' ? 'whsec_live_standin' : 'whsec_test_standin'},whsec_${mode}_rolled` }, { mode, storage });
});
after(async () => env.close());

const ts = () => Math.floor(env.clock.now() / 1000);
const plan = async (token) => (await (await fetch(`${env.url}/account`, { headers: { authorization: `Bearer ${token}` } })).json()).plan;
const checkout = async (token) => {
  const res = await fetch(`${env.url}/billing/checkout`, { method: 'POST', headers: authed(token) });
  return { status: res.status, body: await res.json() };
};
const send = (event, opts = {}) => deliver(env.url, event, opts.secret ?? env.webhookSecret, { timestamp: opts.timestamp ?? ts(), tamper: opts.tamper });

let token;
let subId;

test(`checkout creates a ${mode}-mode subscription session for the signed-in account`, async () => {
  ({ token } = await appSignIn(env, { sub: 'buyer-1' }));
  assert.equal(await plan(token), 'free');
  const r = await checkout(token);
  assert.equal(r.status, 200);
  assert.match(r.body.url, /^https:\/\/checkout\.stripe\.test\//);
  const calls = env.stripe.requests;
  assert.ok(calls.every((c) => c.version === STRIPE_API_VERSION), 'every Stripe call pins the API version');
  const customer = calls.find((c) => c.path === '/v1/customers');
  assert.equal(customer.form.email, undefined, 'no email is sent to Stripe');
  assert.ok(customer.idempotencyKey, 'customer creation is idempotent');
  const session = calls.find((c) => c.path === '/v1/checkout/sessions');
  assert.equal(session.form.mode, 'subscription');
  assert.equal(session.form['line_items[0][price]'], env.stripe.env.STRIPE_PRICE_ID);
  assert.equal(session.form['line_items[0][quantity]'], '1');
  assert.match(session.form.client_reference_id, /^acct_/);
  assert.equal(session.form['subscription_data[metadata][account]'], session.form.client_reference_id);
  assert.equal(await plan(token), 'free', 'opening checkout alone does not give Premium');
});

test('the paid checkout, delivered as signed webhooks, turns Premium on', async () => {
  const sessionId = [...env.stripe.sessions.keys()].at(-1);
  const events = env.stripe.completeCheckout(sessionId);
  subId = events[1].data.object.id;
  for (const e of events) {
    const r = await send(e);
    assert.equal(r.status, 200, JSON.stringify(r.body));
  }
  assert.equal(await plan(token), 'premium');
  const again = await checkout(token);
  assert.equal(again.status, 409, 'a second purchase is refused while Premium is active');
});

test('a replayed event (same id) is acknowledged as a duplicate, and its effect, read back from Stripe, is the same', async () => {
  // Since follow-up 6 an event is recorded only after its effect succeeded, so a replay runs the effect
  // again: harmless, because every effect reads Stripe's current state.
  const e = env.stripe.setStatus(subId, 'active');
  const first = await send(e);
  assert.equal(first.body.duplicate, undefined);
  const second = await send(e);
  assert.equal(second.status, 200);
  assert.equal(second.body.duplicate, true);
  assert.equal(await plan(token), 'premium');
});

test('webhooks without a valid signature, or too old, are refused', async () => {
  const e = env.stripe.event('customer.subscription.deleted', { id: subId, object: 'subscription', status: 'canceled' });
  assert.equal((await send(e, { secret: 'whsec_wrong' })).status, 400, 'wrong secret');
  assert.equal((await send(e, { timestamp: ts() - 600 })).status, 400, 'older than five minutes');
  assert.equal((await send(e, { timestamp: ts() + 600 })).status, 400, 'from the future');
  const missing = await fetch(`${env.url}/stripe/webhook`, { method: 'POST', body: JSON.stringify(e) });
  assert.equal(missing.status, 400, 'no signature');
  assert.equal(await plan(token), 'premium', 'none of them changed anything');
});

test('a changed body fails the signature', async () => {
  const e = env.stripe.event('customer.subscription.updated', { id: subId, object: 'subscription', status: 'active', customer: 'x' });
  const r = await send(e, { tamper: true });
  assert.equal(r.status, 400);
});

test('a rolled signing secret is accepted while both are active', async () => {
  const r = await send(env.stripe.setStatus(subId, 'active'), { secret: `whsec_${mode}_rolled` });
  assert.equal(r.status, 200);
});

test('the subscription life cycle sets and removes Premium', async () => {
  await send(env.stripe.setStatus(subId, 'past_due'));
  assert.equal(await plan(token), 'premium', 'past_due keeps Premium while Stripe retries the card');
  await send(env.stripe.setStatus(subId, 'unpaid'));
  assert.equal(await plan(token), 'free', 'unpaid removes it');
  await send(env.stripe.setStatus(subId, 'active'));
  assert.equal(await plan(token), 'premium', 'paying again restores it');
  await send(env.stripe.setStatus(subId, 'canceled'));
  assert.equal(await plan(token), 'free', 'canceled removes it');
});

test('events out of order follow Stripe’s current state, not the event body', async () => {
  // An old "created" event arrives after the cancellation: the service reads
  // the subscription from Stripe and stays Free.
  const stale = env.stripe.event('customer.subscription.created', { id: subId, object: 'subscription', status: 'active', customer: env.stripe.subscriptions.get(subId).customer });
  await send(stale);
  assert.equal(await plan(token), 'free');
});

test('Premium opens the model endpoint; Free gets a plain refusal', async () => {
  const { token: other } = await appSignIn(env, { sub: 'buyer-2' });
  const body = JSON.stringify({ model: 'flow-flagship', messages: [{ role: 'user', content: 'Hello' }] });
  const refused = await fetch(`${env.url}/v1/chat/completions`, { method: 'POST', headers: authed(other), body });
  assert.equal(refused.status, 402);
  const { body: c } = await checkout(other);
  for (const e of env.stripe.completeCheckout(c.url.split('/').pop())) await send(e);
  const ok = await fetch(`${env.url}/v1/chat/completions`, { method: 'POST', headers: authed(other), body });
  assert.equal(ok.status, 200);
  const models = await (await fetch(`${env.url}/v1/models`, { headers: authed(other) })).json();
  assert.equal(models.data[0].id, 'flow-flagship');
});

test('the Premium ids are the two brand.json names (L42): Flagship strong, Clipper fast', () => {
  const brand = JSON.parse(readFileSync(new URL('../../../brand.json', import.meta.url), 'utf8'));
  const ids = premiumIds();
  assert.deepEqual(ids, { strong: brand.models.flagship.id, fast: brand.models.clipper.id });
  assert.deepEqual(ids, { strong: 'flow-flagship', fast: 'flow-clipper' });
  assert.ok(Object.isFrozen(ids));
});

test('the customer portal opens for an account with a subscription', async () => {
  const res = await fetch(`${env.url}/billing/portal`, { method: 'POST', headers: authed(token) });
  assert.equal(res.status, 200);
  assert.match((await res.json()).url, /^https:\/\/billing\.stripe\.test\//);
  // The configuration the setup command made (invoices, card update, cancel at the end of the period); live mode requires it.
  const call = env.stripe.requests.findLast((r) => r.path === '/v1/billing_portal/sessions');
  assert.equal(call.form.configuration, mode === 'live' ? 'bpc_live_standin' : undefined);
  assert.equal(call.form.return_url, `${env.config.siteUrl}/#pricing`);
  const { token: fresh } = await appSignIn(env, { sub: 'never-bought' });
  const none = await fetch(`${env.url}/billing/portal`, { method: 'POST', headers: authed(fresh) });
  assert.equal(none.status, 409);
});

test(`an event of the other mode is refused, even with the right signature (this service runs in ${mode} mode)`, async () => {
  const other = { ...env.stripe.setStatus(subId, 'canceled'), id: `evt_other_${mode}`, livemode: mode !== 'live' };
  const r = await send(other);
  assert.equal(r.status, 400);
  assert.equal(r.body.error.code, 'wrong_mode');
  // The subscription really is canceled in Stripe, but the event of the other mode changed nothing.
  env.stripe.subscriptions.get(subId).status = 'active';
  const same = await send(env.stripe.setStatus(subId, 'active'));
  assert.equal(same.status, 200);
});

test('two checkouts at once open one purchase, and an account that still has a plan cannot buy a second', async () => {
  const { token: t } = await appSignIn(env, { sub: 'two-tabs' });
  const made = () => env.stripe.requests.filter((r) => r.path === '/v1/checkout/sessions' && r.method === 'POST').length;
  const before = made();
  const [a, b] = await Promise.all([checkout(t), checkout(t)]);
  assert.equal(a.status, 200);
  assert.equal(b.status, 200);
  assert.equal(a.body.url, b.body.url, 'the second tab gets the same open checkout');
  assert.equal(made(), before + 1, 'one checkout session was made');
  const events = env.stripe.completeCheckout(a.body.url.split('/').pop());
  for (const e of events) await send(e);
  const sub = events[1].data.object.id;
  // The card fails for good: Premium goes, but the subscription still exists and may bill.
  await send(env.stripe.setStatus(sub, 'unpaid'));
  assert.equal(await plan(t), 'free');
  const again = await checkout(t);
  assert.equal(again.status, 409);
  // Since the second review each state says what to do: here, fix the card.
  assert.equal(again.body.error.code, 'payment_needed');
});

test('Premium follows every subscription of the customer: ending the newer one keeps Premium while the older one bills', async () => {
  const { token: t } = await appSignIn(env, { sub: 'paid-twice' });
  const { body } = await checkout(t);
  const events = env.stripe.completeCheckout(body.url.split('/').pop());
  for (const e of events) await send(e);
  const first = events[1].data.object;
  const [created, second] = env.stripe.addSubscription(first.customer, first.metadata);
  await send(created);
  assert.equal(await plan(t), 'premium');
  await send(env.stripe.setStatus(second.id, 'canceled'));
  assert.equal(await plan(t), 'premium', 'the older subscription still bills, so Premium stays');
  await send(env.stripe.setStatus(first.id, 'canceled'));
  assert.equal(await plan(t), 'free', 'with none left, Premium ends');
});

test('Stripe error text never reaches the client', async () => {
  const { token: t } = await appSignIn(env, { sub: 'stripe-error' });
  env.stripe.failNext = { status: 400, message: 'Your account acct_1SECRET cannot make charges right now.' };
  const r = await checkout(t);
  assert.equal(r.status, 502);
  assert.ok(!JSON.stringify(r.body).includes('acct_1SECRET'), JSON.stringify(r.body));
});

test('the provider’s error text never reaches the client', async () => {
  const { token: t } = await appSignIn(env, { sub: 'provider-error' });
  const { body } = await checkout(t);
  for (const e of env.stripe.completeCheckout(body.url.split('/').pop())) await send(e);
  env.upstream.status = 402;
  try {
    const res = await fetch(`${env.url}/v1/chat/completions`, { method: 'POST', headers: authed(t), body: JSON.stringify({ model: 'x', messages: [{ role: 'user', content: 'Hi' }] }) });
    const text = await res.text();
    assert.equal(res.status, 502);
    assert.ok(!text.includes('3.21') && !text.includes('sk-or'), text);
  } finally {
    env.upstream.status = 200;
  }
});

/** Signs in, buys Premium, and returns the token and the subscription. */
async function buy(sub) {
  const { token: t } = await appSignIn(env, { sub });
  const { body } = await checkout(t);
  const events = env.stripe.completeCheckout(body.url.split('/').pop());
  for (const e of events) await send(e);
  return { t, sub: events[1].data.object };
}

test('an unfinished first payment does not block a new checkout: the old one is ended and a fresh one opens', async () => {
  const { t, sub } = await buy('incomplete-buyer');
  await send(env.stripe.setStatus(sub.id, 'incomplete'));
  assert.equal(await plan(t), 'free');
  const again = await checkout(t);
  assert.equal(again.status, 200, JSON.stringify(again.body));
  assert.match(again.body.url, /^https:\/\/checkout\.stripe\.test\//);
  assert.ok(env.stripe.canceled.includes(sub.id), 'the unfinished subscription was ended');
});

test('unpaid and paused plans say what to do instead of "you already have a plan"', async () => {
  const a = await buy('unpaid-buyer');
  await send(env.stripe.setStatus(a.sub.id, 'unpaid'));
  const unpaid = await checkout(a.t);
  assert.equal(unpaid.status, 409);
  assert.equal(unpaid.body.error.code, 'payment_needed');
  assert.match(unpaid.body.error.message, /Manage plan/);
  const b = await buy('paused-buyer');
  await send(env.stripe.setStatus(b.sub.id, 'paused'));
  const paused = await checkout(b.t);
  assert.equal(paused.status, 409);
  assert.equal(paused.body.error.code, 'paused');
  assert.match(paused.body.error.message, /Manage plan/);
});

test('a customer deleted in Stripe is replaced on the next checkout', async () => {
  const { t, sub } = await buy('deleted-customer');
  env.stripe.deleteCustomer(sub.customer);
  await send(env.stripe.setStatus(sub.id, 'canceled'));
  const made = env.stripe.requests.filter((r) => r.path === '/v1/customers' && r.method === 'POST').length;
  const again = await checkout(t);
  assert.equal(again.status, 200, JSON.stringify(again.body));
  assert.equal(env.stripe.requests.filter((r) => r.path === '/v1/customers' && r.method === 'POST').length, made + 1, 'a new customer was made');
});

test('a lost dispute ends Premium and the subscription; a refund or a won dispute does not change it', async () => {
  const { t, sub } = await buy('disputed');
  await send(env.stripe.refund(sub.customer));
  assert.equal(await plan(t), 'premium', 'a refund alone leaves the plan as it is');
  await send(env.stripe.dispute(sub.customer, 'won'));
  assert.equal(await plan(t), 'premium');
  await send(env.stripe.dispute(sub.customer, 'lost'));
  assert.equal(await plan(t), 'free');
  assert.ok(env.stripe.canceled.includes(sub.id), 'the subscription was ended so it does not bill again');
});

test('a closed dispute is read back from Stripe: a forged "lost" in the event body ends nothing', async () => {
  const { t, sub } = await buy('dispute-forged');
  const charge = env.stripe.charge(sub.customer);
  // Signed like a real event, but no such dispute exists in Stripe.
  const forged = env.stripe.event('charge.dispute.closed', { id: 'dp_forged', object: 'dispute', charge: charge.id, status: 'lost' });
  assert.equal((await send(forged)).status, 200);
  assert.equal(await plan(t), 'premium', 'a dispute Stripe does not have changes nothing');
  // A real dispute Stripe reports as won, with "lost" written into the event body.
  const won = env.stripe.dispute(sub.customer, 'won');
  won.id = `${won.id}_body`;
  won.data.object.status = 'lost';
  assert.equal((await send(won)).status, 200);
  assert.equal(await plan(t), 'premium', 'the status comes from Stripe, not from the event');
  assert.ok(!env.stripe.canceled.includes(sub.id), 'no subscription was ended');
});

/** Signs in and starts a purchase paid with a delayed method (still processing). */
async function buyDelayed(who) {
  const { token: t } = await appSignIn(env, { sub: who });
  const { body } = await checkout(t);
  const sessionId = body.url.split('/').pop();
  const events = env.stripe.startProcessing(sessionId);
  for (const e of events) await send(e);
  return { t, sub: events[1].data.object, sessionId };
}
const accountOfToken = async (t) => (await fetch(`${env.url}/account`, { headers: { authorization: `Bearer ${t}` } })).json();

test('a payment still processing: nothing is cancelled, no plan yet, and the screens say it is being processed', async () => {
  const { t, sub } = await buyDelayed('delayed-processing');
  const account = await accountOfToken(t);
  assert.equal(account.plan, 'free');
  assert.equal(account.status, 'processing');
  const again = await checkout(t);
  assert.equal(again.status, 409);
  assert.equal(again.body.error.code, 'payment_processing');
  assert.match(again.body.error.message, /being processed/);
  assert.ok(!env.stripe.canceled.includes(sub.id), 'a subscription whose payment is processing is never cancelled');
});

test('a delayed payment that clears turns Premium on', async () => {
  const { t, sub } = await buyDelayed('delayed-success');
  for (const e of env.stripe.paymentSucceeded(sub.id)) await send(e);
  assert.equal(await plan(t), 'premium');
  assert.ok(!env.stripe.canceled.includes(sub.id));
});

test('a delayed first payment that Checkout reports failed (checkout.session.async_payment_failed) ends the unfinished subscription', async () => {
  const { t, sub, sessionId } = await buyDelayed('async-failed');
  const r = await send(env.stripe.asyncPaymentFailed(sessionId));
  assert.equal(r.status, 200, JSON.stringify(r.body));
  assert.equal(await plan(t), 'free');
  assert.ok(env.stripe.canceled.includes(sub.id), 'it can never charge later');
  assert.notEqual((await accountOfToken(t)).status, 'processing');
});

test('a delayed payment that fails ends the unfinished subscription, and no plan is given', async () => {
  const { t, sub } = await buyDelayed('delayed-failure');
  for (const e of env.stripe.paymentFailed(sub.id)) await send(e);
  assert.equal(await plan(t), 'free');
  assert.ok(env.stripe.canceled.includes(sub.id), 'the failed subscription was cancelled so it can never charge later');
  const account = await accountOfToken(t);
  assert.notEqual(account.status, 'processing');
});

test(`a failed renewal keeps Premium for ${PLAN.pastDueGraceDays} days from when it failed, then ends it until the invoice is paid`, async () => {
  const { t, sub } = await buy('renewal-fails');
  const failed = env.stripe.renewalFails(sub.id);
  // Stripe's events can arrive late: the grace counts from the renewal Stripe could not collect, not from the event.
  // (A day late, so the test holds for any grace of two days or more.)
  env.clock.advance(1 * DAY);
  for (const e of failed) assert.equal((await send(e)).status, 200);
  assert.equal(await plan(t), 'premium', 'while Stripe retries the card');
  env.clock.advance((PLAN.pastDueGraceDays - 2) * DAY);
  // Another failed try does not move the start of the grace.
  assert.equal((await send(env.stripe.event('invoice.payment_failed', { id: `in_retry_${mode}`, object: 'invoice', subscription: sub.id }))).status, 200);
  assert.equal(await plan(t), 'premium', `day ${PLAN.pastDueGraceDays - 1}: still within the grace`);
  env.clock.advance(2 * DAY);
  const account = await (await fetch(`${env.url}/account`, { headers: { authorization: `Bearer ${t}` } })).json();
  assert.equal(account.plan, 'free', `day ${PLAN.pastDueGraceDays + 1}: Premium has ended, whatever the dashboard's retry settings`);
  assert.equal(account.status, 'past_due');
  const chat = await fetch(`${env.url}/v1/chat/completions`, { method: 'POST', headers: authed(t), body: JSON.stringify({ model: 'x', messages: [{ role: 'user', content: 'Hi' }] }) });
  assert.equal(chat.status, 402, 'the models are closed too');
  const again = await checkout(t);
  assert.equal(again.status, 409);
  assert.equal(again.body.error.code, 'payment_needed', 'the plan still exists: fix the card, never buy twice');
  for (const e of env.stripe.renewalPaid(sub.id)) assert.equal((await send(e)).status, 200);
  assert.equal(await plan(t), 'premium', 'the paid invoice brings it back');
  // A later failure starts a new grace.
  for (const e of env.stripe.renewalFails(sub.id)) await send(e);
  assert.equal(await plan(t), 'premium');
});

test('a renewal left unpaid blocks a new checkout after the plan ends, until it is paid', async () => {
  const { t, sub } = await buy('renewal-unpaid');
  for (const e of env.stripe.renewalFails(sub.id)) await send(e);
  // Every retry failed and Stripe cancelled the plan; the renewal's invoice is still open.
  await send(env.stripe.setStatus(sub.id, 'canceled'));
  assert.equal(await plan(t), 'free');
  const made = () => env.stripe.requests.filter((r) => r.path === '/v1/checkout/sessions' && r.method === 'POST').length;
  const before = made();
  const open = await checkout(t);
  assert.equal(open.status, 409, JSON.stringify(open.body));
  assert.equal(open.body.error.code, 'invoice_unpaid');
  assert.equal(open.body.error.message, 'An earlier invoice is still unpaid. Pay it, or update your card, in Manage plan first. Then you can get Premium again.');
  // Marked uncollectible, it is still unpaid.
  env.stripe.invoiceUncollectible(sub.id);
  const uncollectible = await checkout(t);
  assert.equal(uncollectible.status, 409);
  assert.equal(uncollectible.body.error.code, 'invoice_unpaid');
  assert.equal(made(), before, 'no checkout was opened');
  // "Manage plan" stays open for it.
  assert.equal((await accountOfToken(t)).canManage, true);
  // Paid, a new purchase opens.
  env.stripe.renewalPaid(sub.id);
  const paid = await checkout(t);
  assert.equal(paid.status, 200, JSON.stringify(paid.body));
});

test('a completed checkout whose webhook never arrives shows Premium at the next /account, read from Stripe at most once a minute', async () => {
  const { token: t } = await appSignIn(env, { sub: 'webhook-lost' });
  const { body } = await checkout(t);
  // The customer pays, and none of Stripe's events reach the service.
  env.stripe.completeCheckout(body.url.split('/').pop());
  const reads = () => env.stripe.requests.filter((r) => r.method === 'GET' && r.path === '/v1/subscriptions').length;
  const before = reads();
  const account = await accountOfToken(t);
  assert.equal(account.plan, 'premium', JSON.stringify(account));
  assert.equal(account.status, 'active');
  assert.ok(reads() > before, 'the subscriptions were read from Stripe');
  // Once Premium is on, /account reads nothing from Stripe.
  const on = reads();
  await accountOfToken(t);
  assert.equal(reads(), on);
});

test('the re-read for an account without Premium is limited to once a minute, and a Stripe failure leaves /account answering', async () => {
  const { t, sub } = await buy('reread-limit');
  await send(env.stripe.setStatus(sub.id, 'canceled'));
  const reads = () => env.stripe.requests.filter((r) => r.method === 'GET' && r.path === '/v1/subscriptions').length;
  env.clock.advance(61_000);
  const before = reads();
  assert.equal((await accountOfToken(t)).plan, 'free');
  const first = reads();
  assert.ok(first > before, 'read once');
  await accountOfToken(t);
  await accountOfToken(t);
  assert.equal(reads(), first, 'not again within the minute');
  env.clock.advance(61_000);
  env.stripe.failReads = 1;
  const logged = env.logs.length;
  const res = await fetch(`${env.url}/account`, { headers: { authorization: `Bearer ${t}` } });
  assert.equal(res.status, 200, 'Stripe failing does not break /account');
  assert.equal((await res.json()).plan, 'free');
  assert.ok(env.logs.slice(logged).some((l) => /re-reading the plan from Stripe failed/.test(l)), env.logs.slice(logged).join('\n'));
  assert.ok(!env.logs.join('\n').includes('having a moment'), "Stripe's words are not logged");
  env.stripe.failReads = 0;
});

test('a lost cancellation is repaired when the account asks for models: Stripe is read again at most once an hour', async () => {
  const { t, sub } = await buy('cancel-lost');
  // Stripe ended the plan, and its event never arrived.
  env.stripe.subscriptions.get(sub.id).status = 'canceled';
  const model = () => fetch(`${env.url}/v1/chat/completions`, { method: 'POST', headers: authed(t), body: JSON.stringify({ model: 'x', messages: [{ role: 'user', content: 'Hi' }] }) });
  const reads = () => env.stripe.requests.filter((r) => r.method === 'GET' && r.path === '/v1/subscriptions').length;
  let res = await model();
  assert.equal(res.status, 200, 'the plan was read from Stripe less than an hour ago');
  await res.arrayBuffer();
  env.clock.advance(61 * 60_000);
  const before = reads();
  res = await model();
  assert.equal(res.status, 402, 'an hour later Stripe is read again, and the plan has ended');
  await res.arrayBuffer();
  assert.ok(reads() > before);
  assert.equal(await plan(t), 'free');
});

test('the hourly read is limited even when Stripe fails: one try an hour, and the request is served meanwhile', async () => {
  const { t } = await buy('recheck-fails');
  env.clock.advance(61 * 60_000);
  env.stripe.failReads = 1000;
  try {
    const model = () => fetch(`${env.url}/v1/chat/completions`, { method: 'POST', headers: authed(t), body: JSON.stringify({ model: 'x', messages: [{ role: 'user', content: 'Hi' }] }) });
    const tries = () => env.stripe.requests.filter((r) => r.method === 'GET').length;
    const before = tries();
    for (let i = 0; i < 3; i++) {
      const res = await model();
      assert.equal(res.status, 200, 'Stripe failing does not close the models');
      await res.arrayBuffer();
    }
    assert.equal(tries() - before, 1, 'one try in the hour');
  } finally {
    env.stripe.failReads = 0;
  }
});

if (storage === 'remote') {
  /**
   * Runs `fn` with `ops` failing at the door (every call, until it returns), and forget_event with them: a
   * short outage in which the old "record first, forget on failure" would have lost the event for good.
   */
  const failing = async (ops, fn) => {
    const all = [...[ops].flat(), 'forget_event'];
    for (const op of all) env.door.down.add(op);
    try {
      return await fn();
    } finally {
      for (const op of all) env.door.down.delete(op);
    }
  };

  test('a purchase event whose effect fails is answered 503 and not recorded, so Stripe\u2019s retry applies it', async () => {
    // Each storage step of the purchase's effect, failing in turn.
    for (const op of ['account_by_id', 'account_by_customer', 'set_subscription', 'grant_for']) {
      const { token: t } = await appSignIn(env, { sub: `event-fails-${op}-${mode}` });
      const { body } = await checkout(t);
      const [completed] = env.stripe.completeCheckout(body.url.split('/').pop());
      const failed = await failing(op, () => send(completed));
      assert.equal(failed.status, 503, `${op} failing: ${JSON.stringify(failed.body)}`);
      assert.equal(env.db.raw.prepare('SELECT COUNT(*) AS n FROM webhook_events WHERE id = ?').get(completed.id).n, 0, 'not recorded');
      const retried = await send(completed);
      assert.equal(retried.status, 200, JSON.stringify(retried.body));
      assert.equal(retried.body.duplicate, undefined, 'the retry is applied, not answered as a duplicate');
      assert.equal(await plan(t), 'premium', `${op}: the retry gave Premium`);
    }
  });

  test('a cancellation whose effect fails is answered 503, and the retry ends Premium', async () => {
    const { t, sub } = await buy(`cancel-fails-${mode}`);
    const ended = env.stripe.setStatus(sub.id, 'canceled');
    assert.equal((await failing('set_subscription', () => send(ended))).status, 503);
    assert.equal((await send(ended)).status, 200);
    assert.equal(await plan(t), 'free');
  });

  test('when only the record fails after the effect, the effect stands and Stripe gets 200', async () => {
    const { token: t } = await appSignIn(env, { sub: `record-fails-${mode}` });
    const { body } = await checkout(t);
    const events = env.stripe.completeCheckout(body.url.split('/').pop());
    const r = await failing('record_event', () => send(events[0]));
    assert.equal(r.status, 200, JSON.stringify(r.body));
    assert.equal(await plan(t), 'premium');
  });
}

/** Signs in and starts a purchase whose first payment waits for the card holder's bank (3D Secure). */
async function buyConfirming(who) {
  const { token: t } = await appSignIn(env, { sub: who });
  const { body } = await checkout(t);
  const events = env.stripe.startConfirming(body.url.split('/').pop());
  for (const e of events) assert.equal((await send(e)).status, 200);
  return { t, sub: events[1].data.object };
}

test('a payment waiting for the card holder to confirm (3D Secure) is left alone, also after invoice.payment_failed', async () => {
  const { t, sub } = await buyConfirming('confirming-3ds');
  assert.equal(await plan(t), 'free');
  assert.ok(!env.stripe.canceled.includes(sub.id), 'the failed-payment event did not end it');
  const again = await checkout(t);
  assert.equal(again.status, 409);
  assert.equal(again.body.error.code, 'payment_confirming');
  assert.match(again.body.error.message, /confirm the payment/);
  assert.ok(!env.stripe.canceled.includes(sub.id), 'a new checkout did not end it either');
  // The card holder confirms: the payment clears and Premium turns on.
  for (const e of env.stripe.paymentSucceeded(sub.id)) await send(e);
  assert.equal(await plan(t), 'premium');
});

test('an unconfirmed payment that fails or expires is then handled as before', async () => {
  const a = await buyConfirming('confirming-fails');
  for (const e of env.stripe.paymentFailed(a.sub.id)) await send(e);
  assert.ok(env.stripe.canceled.includes(a.sub.id), 'once Stripe says it failed, the unfinished subscription is ended');
  const b = await buyConfirming('confirming-expires');
  await send(env.stripe.expireIncomplete(b.sub.id));
  assert.equal(await plan(b.t), 'free');
  // Its first invoice is still open: an unpaid first payment gave no Premium, so it never blocks a new checkout.
  assert.ok([...env.stripe.invoices.values()].some((x) => x.subscription === b.sub.id && x.status === 'open' && x.billing_reason === 'subscription_create'));
  const again = await checkout(b.t);
  assert.equal(again.status, 200, JSON.stringify(again.body));
});
});

test('signature parsing ignores v0 and debug entries and needs a v1 match', () => {
  const payload = '{"id":"evt_1","type":"x","data":{"object":{}}}';
  const now = Date.now();
  const t = Math.floor(now / 1000);
  const good = signPayload(payload, 'whsec_a', t);
  const header = `${good},v0=deadbeef,secret=whsec_****abcd,destination=we_1,payload=a25aefc6`;
  assert.equal(verifyWebhook(payload, header, ['whsec_a'], { now }).id, 'evt_1');
  assert.throws(() => verifyWebhook(payload, `t=${t},v0=${good.split('v1=')[1]}`, ['whsec_a'], { now }), /Malformed/);
  assert.throws(() => verifyWebhook(payload, good, ['whsec_a'], { now, toleranceSeconds: 0 }), /above zero/);
});

test('a client for one mode: a live key only in live mode, and only a live key there', () => {
  assert.throws(() => stripeClient({ secretKey: 'sk_live_abc', version: STRIPE_API_VERSION }), /live Stripe key is used only in live mode/);
  assert.throws(() => stripeClient({ secretKey: 'rk_live_abc', version: STRIPE_API_VERSION, mode: 'test' }), /live Stripe key is used only in live mode/);
  assert.throws(() => stripeClient({ secretKey: 'sk_test_abc', version: STRIPE_API_VERSION, mode: 'live' }), /needs a live Stripe key/);
  assert.throws(() => stripeClient({ secretKey: 'pk_test_abc', version: STRIPE_API_VERSION }), /not set up/);
  const now = Date.now();
  const signed = (livemode) => {
    const payload = JSON.stringify({ id: 'evt_x', type: 'invoice.paid', livemode, data: { object: {} } });
    return [payload, signPayload(payload, 'whsec_x', Math.floor(now / 1000))];
  };
  assert.throws(() => verifyWebhook(...signed(true), ['whsec_x'], { now }), /live-mode event was sent to the test-mode service/);
  assert.throws(() => verifyWebhook(...signed(false), ['whsec_x'], { now, mode: 'live' }), /test-mode event was sent to the live-mode service/);
  assert.equal(verifyWebhook(...signed(true), ['whsec_x'], { now, mode: 'live' }).id, 'evt_x');
  assert.equal(verifyWebhook(...signed(false), ['whsec_x'], { now }).id, 'evt_x');
});
