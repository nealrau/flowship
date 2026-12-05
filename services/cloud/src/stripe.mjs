// Stripe over REST, with the API version pinned on every request, and webhook
// signature checks done by hand as docs.stripe.com/webhooks describes:
// HMAC-SHA256 over "<t>.<raw body>" with the endpoint secret, compared in
// constant time against every v1 entry, and a timestamp tolerance.

import { createHmac, timingSafeEqual } from 'node:crypto';
import { isLiveStripeKey, isTestStripeKey } from './config.mjs';

export class StripeError extends Error {
  constructor(message, status = 502, code = 'stripe_error') {
    super(message);
    this.status = status;
    this.code = code;
  }
}

/** Form-encodes nested params the way Stripe expects (a[b][0][c]=v). */
export function formEncode(params, prefix = '', out = new URLSearchParams()) {
  for (const [key, value] of Object.entries(params ?? {})) {
    if (value === undefined || value === null) continue;
    const name = prefix ? `${prefix}[${key}]` : key;
    if (Array.isArray(value)) value.forEach((v, i) => (v && typeof v === 'object' ? formEncode(v, `${name}[${i}]`, out) : out.append(`${name}[${i}]`, String(v))));
    else if (typeof value === 'object') formEncode(value, name, out);
    else out.append(name, String(value));
  }
  return out;
}

/**
 * Every Stripe call the service makes in live mode: [method, path, the
 * permission a restricted key needs for it, 'read' or 'write']. A `:id` is one
 * path segment. The live client refuses anything else before it is sent, so a
 * restricted key with these permissions (owner steps, Going live) is all the
 * service needs. The live setup command has its own list (SETUP_CALLS).
 */
export const LIVE_CALLS = [
  ['POST', '/v1/customers', 'Customers', 'write'],
  ['GET', '/v1/customers/:id', 'Customers', 'read'],
  ['POST', '/v1/checkout/sessions', 'Checkout Sessions', 'write'],
  ['GET', '/v1/checkout/sessions', 'Checkout Sessions', 'read'],
  ['POST', '/v1/billing_portal/sessions', 'Customer portal', 'write'],
  ['GET', '/v1/subscriptions', 'Subscriptions', 'read'],
  ['GET', '/v1/subscriptions/:id', 'Subscriptions', 'read'],
  ['DELETE', '/v1/subscriptions/:id', 'Subscriptions', 'write'],
  ['GET', '/v1/payment_intents', 'PaymentIntents', 'read'],
  ['GET', '/v1/invoices', 'Invoices', 'read'],
  ['GET', '/v1/charges/:id', 'Charges', 'read'],
  ['GET', '/v1/disputes/:id', 'Disputes', 'read'],
];

/** True when `method path` is one of `calls` (a `:id` matches one path segment). */
export function allowedCall(calls, method, path) {
  return calls.some(([m, p]) => m === method && new RegExp(`^${p.replace(/:id/g, '[^/]+')}$`).test(path));
}

/**
 * The permissions a restricted key needs for `calls`, one per resource, write
 * when any call writes: [[resource, 'read' | 'write']], in the order first used.
 */
export function permissionsFor(calls) {
  const out = new Map();
  for (const [, , resource, access] of calls) if (out.get(resource) !== 'write') out.set(resource, access);
  return [...out];
}

/**
 * True when a Stripe answer belongs to `mode`. Every object in it must say so:
 * in live mode `livemode: true` on the object (or on each item of a list); in
 * test mode never `livemode: true`, as before. A deleted stub carries no mode.
 */
export function inMode(json, mode) {
  const items = json?.object === 'list' && Array.isArray(json.data) ? json.data : [json];
  return items.every((o) => (o?.deleted === true && !('livemode' in o)) || (mode === 'live' ? o?.livemode === true : o?.livemode !== true));
}

/**
 * A Stripe client for one mode. `mode` is 'test' unless the caller is the
 * service in live mode (config.stripe.mode, set only when every condition of
 * live mode holds); a live key with any other mode is refused before a request.
 * In live mode only `calls` may be made (LIVE_CALLS, or the setup command's own list).
 */
export function stripeClient({ secretKey, apiBase = 'https://api.stripe.com', version, mode = 'test', calls = LIVE_CALLS }, fetchImpl = fetch) {
  if (isLiveStripeKey(secretKey) && mode !== 'live') throw new StripeError('A live Stripe key is used only in live mode (STRIPE_LIVE=yes). Test mode takes sk_test_ or rk_test_.', 500, 'live_key');
  if (mode === 'live' && !isLiveStripeKey(secretKey)) throw new StripeError('Live mode needs a live Stripe key.', 500, 'test_key');
  if (mode !== 'live' && !isTestStripeKey(secretKey)) throw new StripeError('Stripe is not set up.', 503, 'stripe_not_configured');
  if (!version) throw new StripeError('The Stripe API version must be pinned.', 500);
  const request = async (method, path, params, { idempotencyKey } = {}) => {
    if (mode === 'live' && !allowedCall(calls, method, path)) throw new StripeError(`In live mode this service never calls ${method} ${path}.`, 500, 'call_not_allowed');
    const url = new URL(`${apiBase}${path}`);
    const headers = { authorization: `Bearer ${secretKey}`, 'stripe-version': version, accept: 'application/json' };
    let body;
    if (method === 'GET') {
      for (const [k, v] of formEncode(params)) url.searchParams.append(k, v);
    } else {
      headers['content-type'] = 'application/x-www-form-urlencoded';
      body = formEncode(params).toString();
      if (idempotencyKey) headers['idempotency-key'] = idempotencyKey;
    }
    const res = await fetchImpl(url, { method, headers, body, signal: AbortSignal.timeout(30_000) });
    const json = await res.json().catch(() => ({}));
    if (!res.ok) {
      // The client gets a plain sentence; Stripe's own words go to the service's log only.
      const error = new StripeError('The payment service did not accept the request. Try again in a moment.', 502);
      error.detail = `Stripe answered ${res.status}${json?.error?.code ? ` (${json.error.code})` : ''}: ${json?.error?.message ?? ''}`.trim();
      error.stripeStatus = res.status;
      throw error;
    }
    if (!inMode(json, mode)) throw new StripeError(`Stripe answered in the other mode; this service runs in ${mode} mode.`, 500, 'wrong_mode');
    return json;
  };
  return {
    mode,
    request,
    createCustomer: (params, opts) => request('POST', '/v1/customers', params, opts),
    createCheckoutSession: (params, opts) => request('POST', '/v1/checkout/sessions', params, opts),
    createPortalSession: (params, opts) => request('POST', '/v1/billing_portal/sessions', params, opts),
    getSubscription: (id) => request('GET', `/v1/subscriptions/${encodeURIComponent(id)}`),
    getCustomer: (id) => request('GET', `/v1/customers/${encodeURIComponent(id)}`),
    getCharge: (id) => request('GET', `/v1/charges/${encodeURIComponent(id)}`),
    /** A dispute as Stripe has it now (its status is never taken from an event body). */
    getDispute: (id) => request('GET', `/v1/disputes/${encodeURIComponent(id)}`),
    /** Ends a subscription now (no further invoices). */
    cancelSubscription: (id) => request('DELETE', `/v1/subscriptions/${encodeURIComponent(id)}`, {}),
    /** The customer's recent payments (to see one that is still processing). */
    listPaymentIntents: (customer) => request('GET', '/v1/payment_intents', { customer, limit: 20 }),
    /** The customer's invoices in one state ('open' or 'uncollectible': not paid). */
    listInvoices: (customer, status) => request('GET', '/v1/invoices', { customer, status, limit: 20 }),
    /** Every subscription of a customer, in any state. */
    listSubscriptions: (customer) => request('GET', '/v1/subscriptions', { customer, status: 'all', limit: 100 }),
    /** The customer's checkout sessions that are still open. */
    listCheckoutSessions: (customer) => request('GET', '/v1/checkout/sessions', { customer, status: 'open', limit: 10 }),
    /** Every checkout session in one state made since `createdGte` (seconds), a page of 100 at a time, newest first. */
    listCheckoutSessionsSince: ({ status, createdGte, startingAfter }) => request('GET', '/v1/checkout/sessions', { status, created: { gte: createdGte }, limit: 100, starting_after: startingAfter }),
  };
}

/** Signs a payload as Stripe does. Used by the tests' stand-in and nothing else. */
export function signPayload(payload, secret, timestamp = Math.floor(Date.now() / 1000)) {
  const sig = createHmac('sha256', secret).update(`${timestamp}.${payload}`).digest('hex');
  return `t=${timestamp},v1=${sig}`;
}

/**
 * Verifies a webhook and returns the parsed event. Throws on a missing or bad
 * signature, or a timestamp outside the tolerance (replayed deliveries).
 * `secrets` may hold more than one while a secret is being rolled. An event of
 * the other mode is refused: a live service takes only `livemode: true`, a test
 * service never takes it.
 */
export function verifyWebhook(rawBody, header, secrets, { toleranceSeconds = 300, now = Date.now(), mode = 'test' } = {}) {
  if (!secrets?.length) throw new StripeError('Webhooks are not set up.', 503, 'webhooks_not_configured');
  if (!(toleranceSeconds > 0)) throw new StripeError('The webhook tolerance must be above zero.', 500);
  if (typeof header !== 'string' || !header) throw new StripeError('Missing Stripe signature.', 400, 'bad_signature');
  let timestamp = null;
  const signatures = [];
  for (const item of header.split(',')) {
    const at = item.indexOf('=');
    if (at < 0) continue;
    const key = item.slice(0, at).trim();
    const value = item.slice(at + 1).trim();
    if (key === 't') timestamp = Number(value);
    else if (key === 'v1') signatures.push(value);
    // v0, secret, destination and payload entries are ignored on purpose.
  }
  if (!Number.isFinite(timestamp) || signatures.length === 0) throw new StripeError('Malformed Stripe signature.', 400, 'bad_signature');
  const payload = Buffer.isBuffer(rawBody) ? rawBody.toString('utf8') : String(rawBody);
  const matched = secrets.some((secret) => {
    const expected = Buffer.from(createHmac('sha256', secret).update(`${timestamp}.${payload}`).digest('hex'));
    return signatures.some((s) => {
      const given = Buffer.from(s);
      return given.length === expected.length && timingSafeEqual(given, expected);
    });
  });
  if (!matched) throw new StripeError('The Stripe signature does not match.', 400, 'bad_signature');
  if (Math.abs(Math.floor(now / 1000) - timestamp) > toleranceSeconds) throw new StripeError('The Stripe event is too old.', 400, 'stale_signature');
  let event;
  try {
    event = JSON.parse(payload);
  } catch {
    throw new StripeError('The Stripe event is not JSON.', 400, 'bad_payload');
  }
  if (mode === 'live' && event?.livemode !== true) throw new StripeError('A test-mode event was sent to the live-mode service. It is refused.', 400, 'wrong_mode');
  if (mode !== 'live' && event?.livemode === true) throw new StripeError('A live-mode event was sent to the test-mode service. It is refused.', 400, 'wrong_mode');
  return event;
}

/**
 * The event types the service acts on (app.mjs, webhook). The webhook endpoint
 * in Stripe, `stripe listen`, and scripts/forward-events.mjs use this list.
 */
export const WEBHOOK_EVENTS = [
  'checkout.session.completed',
  'checkout.session.async_payment_succeeded',
  'checkout.session.async_payment_failed',
  'customer.subscription.created',
  'customer.subscription.updated',
  'customer.subscription.deleted',
  'invoice.paid',
  'invoice.payment_failed',
  'payment_intent.processing',
  'payment_intent.succeeded',
  'payment_intent.payment_failed',
  'charge.dispute.closed',
];

/**
 * What a Checkout Session must never carry with Managed Payments on (Stripe is
 * the seller of record): Stripe collects the tax itself, the subscription's
 * default payment method cannot be set through the API, and Stripe sends the
 * receipts and invoices itself.
 */
export const MANAGED_PAYMENTS_UNSUPPORTED = ['automatic_tax', 'customer_update', 'invoice_creation', 'subscription_data.default_payment_method'];

/**
 * The Checkout Session for one purchase: Stripe-hosted, subscription mode, the
 * flat monthly price paid up front, flexible billing mode. With Managed
 * Payments, `managed_payments[enabled]`; otherwise, with Stripe Tax,
 * `automatic_tax[enabled]` (and the address Checkout collects is saved on the
 * customer, which Stripe Tax needs); with neither, no tax is collected. The
 * session always names the account (client_reference_id and metadata); the
 * customer only when the account has one (with Managed Payments the first
 * purchase makes it), and `expires_at` (seconds) only when asked.
 */
export function checkoutParams(stripe, { account, customer, siteUrl, expiresAt }) {
  const params = {
    mode: 'subscription',
    ...(customer ? { customer } : {}),
    ...(expiresAt ? { expires_at: expiresAt } : {}),
    client_reference_id: account,
    line_items: [{ price: stripe.priceId, quantity: 1 }],
    success_url: `${siteUrl}/?premium=welcome#pricing`,
    cancel_url: `${siteUrl}/#pricing`,
    metadata: { account },
    subscription_data: { metadata: { account }, billing_mode: { type: 'flexible' } },
  };
  if (stripe.managedPayments) params.managed_payments = { enabled: true };
  else if (stripe.automaticTax) Object.assign(params, { automatic_tax: { enabled: true }, customer_update: { address: 'auto' } });
  if (stripe.managedPayments) {
    const has = (key) => key.split('.').reduce((o, k) => (o && typeof o === 'object' ? o[k] : undefined), params) !== undefined;
    const sent = MANAGED_PAYMENTS_UNSUPPORTED.filter(has);
    if (sent.length) throw new StripeError(`A Managed Payments checkout cannot carry ${sent.join(', ')}.`, 500, 'managed_payments');
  }
  return params;
}

/** Subscription states that keep Premium on. past_due keeps it while Stripe retries the card. */
export const PREMIUM_STATUSES = new Set(['active', 'trialing', 'past_due']);
