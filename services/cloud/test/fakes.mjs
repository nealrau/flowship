// Local stand-ins for Google, Stripe and the model provider, so the service's
// tests run offline. Each one checks what the real service would check of the
// requests it gets (PKCE, the pinned Stripe version, test keys).

// The network guard first, before anything else is loaded: no test reaches the network.
import './guard.mjs';
import { createServer } from 'node:http';
import { createHash, generateKeyPairSync, randomBytes, sign } from 'node:crypto';
import { once } from 'node:events';
import { STRIPE_API_VERSION, loadConfig } from '../src/config.mjs';
import { openDb, sqliteStore } from '../src/db.mjs';
import { OPS, remoteStore } from '../src/db-remote.mjs';
import { StorageConflict } from '../src/store.mjs';
import { loadSnapshot } from '../src/meter.mjs';
import { createService } from '../src/app.mjs';
import { signPayload } from '../src/stripe.mjs';
import { namesFrom } from '../src/models.mjs';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { mkdtempSync, readFileSync, readdirSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';

const here = dirname(fileURLToPath(import.meta.url));

// No test may hang: a run still going after two minutes stops with an error.
// The timer does not keep a finished run alive (unref).
setTimeout(() => {
  console.error('The cloud tests ran for over 120 s, so they were stopped. A test is waiting on something that never comes.');
  process.exit(1);
}, 120_000).unref();

/**
 * For scripts a test starts as their own process: `node --import NO_NETWORK script`
 * replaces fetch with one that refuses any address off this computer, so a
 * script under test can never reach Stripe, even if its own refusal broke.
 */
export const NO_NETWORK = `data:text/javascript,${encodeURIComponent(
  "const local=globalThis.fetch;globalThis.fetch=(u,o)=>{const h=new URL(String(u instanceof Request?u.url:u)).hostname;if(!['127.0.0.1','localhost','[::1]'].includes(h))return Promise.reject(new Error('no network in tests: '+h));return local(u,o)};",
)}`;

async function listen(handler) {
  const server = createServer(handler);
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  return { server, url: `http://127.0.0.1:${server.address().port}`, close: () => new Promise((r) => server.close(r)) };
}

async function body(req) {
  const chunks = [];
  for await (const c of req) chunks.push(c);
  return Buffer.concat(chunks).toString('utf8');
}

const json = (res, status, value, headers = {}) => {
  res.writeHead(status, { 'content-type': 'application/json', ...headers });
  res.end(JSON.stringify(value));
};

/* ------------------------------------------------------------ clock */

export function fakeClock(start = Date.now()) {
  const clock = { t: start };
  clock.now = () => clock.t;
  clock.sleep = async (ms) => {
    clock.t += ms;
  };
  clock.advance = (ms) => {
    clock.t += ms;
  };
  return clock;
}

/* ------------------------------------------------------------ Google */

/** The picture claim the Google stand-in sends: an address on googleusercontent.com that is never fetched (photoStandIn serves it). */
export const GOOGLE_PHOTO = 'https://lh3.googleusercontent.com/a/standin-photo=s96-c';
/** A tiny PNG (1 by 1, grey): the bytes the photo stand-in serves. */
export const PHOTO_BYTES = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAACklEQVR4nGNoAAAAggCBd81ytgAAAABJRU5ErkJggg==', 'base64');

/**
 * A stand-in for Google's photo host, as the service's photo fetch (createService's `photoFetch`): it answers
 * only addresses on googleusercontent.com, from `photos` (address -> {status, type, bytes, location}), and lists
 * every address asked for in `asked`. Nothing reaches Google.
 */
export function photoStandIn() {
  const photos = new Map([[GOOGLE_PHOTO, { status: 200, type: 'image/png', bytes: PHOTO_BYTES }]]);
  const asked = [];
  const fetchImpl = async (url, init = {}) => {
    asked.push({ url: String(url), redirect: init.redirect });
    const host = new URL(url).hostname;
    if (!host.endsWith('googleusercontent.com')) throw new Error(`the photo stand-in was asked for ${host}`);
    const p = photos.get(String(url));
    if (!p) return new Response('', { status: 404 });
    const headers = { 'content-type': p.type ?? 'image/png' };
    if (p.location) headers.location = p.location;
    return new Response(p.status === 200 ? p.bytes : null, { status: p.status, headers });
  };
  return { photos, asked, fetch: fetchImpl };
}

export async function fakeGoogle({ clientId = 'client-test.apps.googleusercontent.com', clientSecret = 'google-test-secret', clock }) {
  const { privateKey, publicKey } = generateKeyPairSync('rsa', { modulusLength: 2048 });
  const { privateKey: otherKey } = generateKeyPairSync('rsa', { modulusLength: 2048 });
  const jwk = { ...publicKey.export({ format: 'jwk' }), kid: 'test-key', alg: 'RS256', use: 'sig' };
  const codes = new Map();
  const g = { nextSub: '1000001', tamper: {}, tokenRequests: [], name: 'Never Stored', picture: GOOGLE_PHOTO };
  const issuer = 'https://accounts.google.test';

  const idToken = (claims) => {
    const t = g.tamper;
    const header = { alg: 'RS256', kid: 'test-key', typ: 'JWT' };
    const iat = Math.floor(clock.now() / 1000);
    const payload = {
      iss: t.iss ?? issuer,
      aud: t.aud ?? clientId,
      sub: claims.sub,
      iat,
      exp: t.expired ? iat - 3600 : iat + 3600,
      nonce: t.nonce ?? claims.nonce,
      email: 'never-stored@example.test',
      name: g.name,
      // The profile scope's picture: a Google photo address unless a test sets another (null leaves it out).
      ...(g.picture === null ? {} : { picture: g.picture }),
    };
    const data = `${Buffer.from(JSON.stringify(header)).toString('base64url')}.${Buffer.from(JSON.stringify(payload)).toString('base64url')}`;
    const signature = sign('RSA-SHA256', Buffer.from(data), t.badSignature ? otherKey : privateKey).toString('base64url');
    return `${data}.${signature}`;
  };

  const srv = await listen(async (req, res) => {
    const url = new URL(req.url, 'http://x');
    if (req.method === 'GET' && url.pathname === '/authorize') {
      const p = url.searchParams;
      if (p.get('client_id') !== clientId || p.get('code_challenge_method') !== 'S256' || !p.get('code_challenge') || !p.get('state') || !p.get('nonce')) return json(res, 400, { error: 'invalid_request' });
      const code = `code-${codes.size + 1}-${Math.random().toString(36).slice(2)}`;
      codes.set(code, { challenge: p.get('code_challenge'), nonce: p.get('nonce'), redirectUri: p.get('redirect_uri'), sub: g.nextSub });
      res.writeHead(302, { location: `${p.get('redirect_uri')}?code=${code}&state=${encodeURIComponent(p.get('state'))}` });
      return res.end();
    }
    if (req.method === 'POST' && url.pathname === '/token') {
      const form = new URLSearchParams(await body(req));
      g.tokenRequests.push(Object.fromEntries([...form.keys()].map((k) => [k, k === 'client_secret' || k === 'code_verifier' ? '(set)' : form.get(k)])));
      const entry = codes.get(form.get('code'));
      codes.delete(form.get('code'));
      if (!entry || form.get('client_id') !== clientId || form.get('client_secret') !== clientSecret || form.get('redirect_uri') !== entry.redirectUri) return json(res, 400, { error: 'invalid_grant' });
      const challenge = createHash('sha256').update(form.get('code_verifier') ?? '').digest('base64url');
      if (challenge !== entry.challenge) return json(res, 400, { error: 'invalid_grant', error_description: 'PKCE' });
      return json(res, 200, { access_token: 'ya29.test', id_token: idToken(entry), token_type: 'Bearer', expires_in: 3599 });
    }
    if (req.method === 'GET' && url.pathname === '/certs') return json(res, 200, { keys: [jwk] });
    json(res, 404, {});
  });
  return Object.assign(g, srv, {
    clientId,
    clientSecret,
    issuer,
    env: { GOOGLE_CLIENT_ID: clientId, GOOGLE_CLIENT_SECRET: clientSecret, GOOGLE_AUTH_URL: `${srv.url}/authorize`, GOOGLE_TOKEN_URL: `${srv.url}/token`, GOOGLE_JWKS_URL: `${srv.url}/certs`, GOOGLE_ISSUERS: issuer },
  });
}

/* ------------------------------------------------------------ Stripe */

/**
 * Stripe in one mode: 'test' (sk_test_standin, every object livemode: LIVE) or
 * 'live' (sk_live_standin, livemode: true). Both keys are stand-ins: no real key
 * is ever used, and nothing here reaches Stripe.
 */
export async function fakeStripe({ mode = 'test', secretKey = mode === 'live' ? 'sk_live_standin' : 'sk_test_standin', clock }) {
  const LIVE = mode === 'live';
  const s = {
    mode,
    customers: new Map(),
    sessions: new Map(),
    subscriptions: new Map(),
    charges: new Map(),
    disputes: new Map(),
    paymentIntents: new Map(),
    invoices: new Map(),
    products: new Map(),
    prices: new Map(),
    portalConfigurations: [],
    webhookEndpoints: [],
    webhookSecrets: new Map(),
    events: [],
    deletedCustomers: new Set(),
    canceled: [],
    requests: [],
    seq: 0,
  };
  const id = (prefix) => `${prefix}_${++s.seq}`;
  /** A subscription's item list, with the period starting now (seconds), as Stripe reports it on the item. */
  const period = () => ({ object: 'list', data: [{ id: id('si'), object: 'subscription_item', current_period_start: Math.floor(clock.now() / 1000) }] });
  /** An invoice of a subscription, as Stripe keeps it ('subscription_create' for the first, 'subscription_cycle' for a renewal). */
  const invoice = (sub, billingReason, status) => {
    const inv = { id: id('in'), object: 'invoice', livemode: LIVE, customer: sub.customer, subscription: sub.id, billing_reason: billingReason, status };
    s.invoices.set(inv.id, inv);
    return inv;
  };
  const openInvoiceOf = (subId) => [...s.invoices.values()].reverse().find((x) => x.subscription === subId && (x.status === 'open' || x.status === 'uncollectible'));
  const event = (type, object) => {
    const e = { id: id('evt'), object: 'event', type, livemode: LIVE, created: Math.floor(clock.now() / 1000), api_version: STRIPE_API_VERSION, data: { object: structuredClone(object) } };
    s.events.push(e);
    return e;
  };

  const srv = await listen(async (req, res) => {
    const url = new URL(req.url, 'http://x');
    const text = req.method === 'POST' ? await body(req) : '';
    const form = new URLSearchParams(text);
    s.requests.push({ method: req.method, path: url.pathname, version: req.headers['stripe-version'], idempotencyKey: req.headers['idempotency-key'] ?? null, form: Object.fromEntries(form) });
    if (req.headers.authorization !== `Bearer ${secretKey}`) return json(res, 401, { error: { message: 'Invalid API key.' } });
    if (s.failReads > 0 && req.method === 'GET') {
      s.failReads -= 1;
      return json(res, 500, { error: { message: 'Stripe is having a moment (stand-in).' } });
    }
    if (s.failNext && req.method === 'POST') {
      const f = s.failNext;
      s.failNext = null;
      return json(res, f.status, { error: { code: 'account_invalid', message: f.message } });
    }
    if (req.headers['stripe-version'] !== STRIPE_API_VERSION) return json(res, 400, { error: { message: 'Unpinned or wrong API version.' } });
    if (req.method === 'POST' && url.pathname === '/v1/customers') {
      const c = { id: id('cus'), object: 'customer', livemode: LIVE, email: form.get('email'), metadata: { account: form.get('metadata[account]') } };
      s.customers.set(c.id, c);
      return json(res, 200, c);
    }
    if (req.method === 'POST' && url.pathname === '/v1/checkout/sessions') {
      // A customer, when given, must exist; without one, subscription mode makes one when the customer pays.
      if (form.get('mode') !== 'subscription' || !form.get('line_items[0][price]') || (form.has('customer') && !s.customers.has(form.get('customer')))) return json(res, 400, { error: { message: 'Bad checkout.' } });
      const created = Math.floor(clock.now() / 1000);
      const expiresAt = form.has('expires_at') ? Number(form.get('expires_at')) : created + 86_400;
      if (expiresAt < created + 30 * 60 || expiresAt > created + 86_400) return json(res, 400, { error: { message: 'expires_at must be 30 minutes to 24 hours after creation.' } });
      const cs = {
        id: id(LIVE ? 'cs_live' : 'cs_test'),
        object: 'checkout.session',
        livemode: LIVE,
        mode: 'subscription',
        status: 'open',
        created,
        expires_at: expiresAt,
        managed_payments: { enabled: form.get('managed_payments[enabled]') === 'true' },
        customer: form.get('customer'),
        client_reference_id: form.get('client_reference_id'),
        metadata: { account: form.get('metadata[account]') },
        subscription_metadata: { account: form.get('subscription_data[metadata][account]') },
        price: form.get('line_items[0][price]'),
        success_url: form.get('success_url'),
        subscription: null,
      };
      cs.url = `https://checkout.stripe.test/c/pay/${cs.id}`;
      s.sessions.set(cs.id, cs);
      return json(res, 200, cs);
    }
    if (req.method === 'POST' && url.pathname === '/v1/billing_portal/sessions') {
      if (!s.customers.has(form.get('customer'))) return json(res, 400, { error: { message: 'No such customer.' } });
      const cfg = form.get('configuration');
      if (cfg && !s.portalConfigurations.some((c) => c.id === cfg)) return json(res, 400, { error: { message: 'No such configuration.' } });
      return json(res, 200, { id: id('bps'), object: 'billing_portal.session', livemode: LIVE, url: `https://billing.stripe.test/p/session/${s.seq}` });
    }
    if (req.method === 'GET' && url.pathname === '/v1/subscriptions') {
      const customer = url.searchParams.get('customer');
      if (url.searchParams.get('status') !== 'all') return json(res, 400, { error: { message: 'The service must ask for every status.' } });
      return json(res, 200, { object: 'list', data: [...s.subscriptions.values()].filter((x) => x.customer === customer).reverse(), has_more: false });
    }
    if (req.method === 'GET' && url.pathname === '/v1/checkout/sessions') {
      const customer = url.searchParams.get('customer');
      const status = url.searchParams.get('status');
      const gte = Number(url.searchParams.get('created[gte]') ?? 0);
      const limit = Number(url.searchParams.get('limit') ?? 10);
      // Newest first, as Stripe lists them; by customer when one is named, else every session.
      let list = [...s.sessions.values()].filter((x) => (!customer || x.customer === customer) && (!status || x.status === status) && x.created >= gte).reverse();
      const after = url.searchParams.get('starting_after');
      if (after) list = list.slice(list.findIndex((x) => x.id === after) + 1);
      return json(res, 200, { object: 'list', data: list.slice(0, limit), has_more: list.length > limit });
    }
    const subMatch = /^\/v1\/subscriptions\/([^/]+)$/.exec(url.pathname);
    if (req.method === 'GET' && subMatch) {
      const sub = s.subscriptions.get(decodeURIComponent(subMatch[1]));
      return sub ? json(res, 200, sub) : json(res, 404, { error: { message: 'No such subscription.' } });
    }
    if (req.method === 'DELETE' && subMatch) {
      const sub = s.subscriptions.get(decodeURIComponent(subMatch[1]));
      if (!sub) return json(res, 404, { error: { message: 'No such subscription.' } });
      sub.status = 'canceled';
      s.canceled.push(sub.id);
      return json(res, 200, sub);
    }
    if (req.method === 'GET' && url.pathname === '/v1/events') {
      const types = [...url.searchParams.entries()].filter(([k]) => k.startsWith('types[')).map(([, v]) => v);
      const gte = Number(url.searchParams.get('created[gte]') ?? 0);
      const limit = Number(url.searchParams.get('limit') ?? 10);
      // As Stripe lists them: newest `created` first; within one second, the latest made first.
      let list = s.events
        .filter((e) => e.created >= gte && (!types.length || types.includes(e.type)))
        .slice()
        .reverse()
        .sort((a, b) => b.created - a.created);
      const after = url.searchParams.get('starting_after');
      if (after) list = list.slice(list.findIndex((e) => e.id === after) + 1);
      return json(res, 200, { object: 'list', data: list.slice(0, limit), has_more: list.length > limit });
    }
    if (req.method === 'GET' && url.pathname === '/v1/invoices') {
      const customer = url.searchParams.get('customer');
      const status = url.searchParams.get('status');
      const limit = Number(url.searchParams.get('limit') ?? 10);
      const list = [...s.invoices.values()].filter((x) => x.customer === customer && (!status || x.status === status)).reverse();
      return json(res, 200, { object: 'list', data: list.slice(0, limit), has_more: list.length > limit });
    }
    if (req.method === 'GET' && url.pathname === '/v1/payment_intents') {
      const customer = url.searchParams.get('customer');
      return json(res, 200, { object: 'list', data: [...s.paymentIntents.values()].filter((x) => x.customer === customer), has_more: false });
    }
    if (req.method === 'GET' && url.pathname === '/v1/products') {
      const active = url.searchParams.get('active');
      const list = [...s.products.values()].filter((p) => active === null || String(p.active) === active);
      return json(res, 200, { object: 'list', data: list, has_more: false });
    }
    if (req.method === 'POST' && url.pathname === '/v1/products') {
      const p = { id: id('prod'), object: 'product', livemode: LIVE, active: true, name: form.get('name'), tax_code: form.get('tax_code'), metadata: { flowship: form.get('metadata[flowship]') ?? undefined } };
      s.products.set(p.id, p);
      return json(res, 200, p);
    }
    const prodMatch = /^\/v1\/products\/([^/]+)$/.exec(url.pathname);
    if (req.method === 'POST' && prodMatch) {
      const p = s.products.get(decodeURIComponent(prodMatch[1]));
      if (!p) return json(res, 404, { error: { message: 'No such product.' } });
      if (form.has('tax_code')) p.tax_code = form.get('tax_code');
      return json(res, 200, p);
    }
    if (req.method === 'GET' && url.pathname === '/v1/prices') {
      const keys = [...url.searchParams.entries()].filter(([k]) => k.startsWith('lookup_keys[')).map(([, v]) => v);
      const list = [...s.prices.values()].filter((p) => (!keys.length || keys.includes(p.lookup_key)) && (url.searchParams.get('active') === null || String(p.active) === url.searchParams.get('active')));
      return json(res, 200, { object: 'list', data: list, has_more: false });
    }
    if (req.method === 'POST' && url.pathname === '/v1/prices') {
      if (!s.products.has(form.get('product'))) return json(res, 400, { error: { message: 'No such product.' } });
      const p = {
        id: id(LIVE ? 'price_live' : 'price_test'),
        object: 'price',
        livemode: LIVE,
        active: true,
        product: form.get('product'),
        currency: form.get('currency'),
        unit_amount: Number(form.get('unit_amount')),
        recurring: { interval: form.get('recurring[interval]'), interval_count: Number(form.get('recurring[interval_count]') ?? 1) },
        lookup_key: form.get('lookup_key'),
        tax_behavior: form.get('tax_behavior') ?? 'unspecified',
        type: 'recurring',
      };
      // A lookup key belongs to one price; another price keeps it only when it is moved on purpose.
      for (const other of s.prices.values()) {
        if (other.lookup_key === p.lookup_key) {
          if (form.get('transfer_lookup_key') !== 'true') return json(res, 400, { error: { message: 'A price with this lookup key exists.' } });
          other.lookup_key = null;
        }
      }
      s.prices.set(p.id, p);
      return json(res, 200, p);
    }
    if (req.method === 'GET' && url.pathname === '/v1/billing_portal/configurations') {
      const def = url.searchParams.get('is_default');
      const active = url.searchParams.get('active');
      return json(res, 200, { object: 'list', data: s.portalConfigurations.filter((c) => (def === null || String(c.is_default) === def) && (active === null || String(c.active) === active)), has_more: false });
    }
    const portalForm = (c) => {
      const f = (k) => form.get(`features[${k}]`);
      c.features = {
        invoice_history: { enabled: f('invoice_history][enabled') === 'true' },
        payment_method_update: { enabled: f('payment_method_update][enabled') === 'true' },
        subscription_cancel: { enabled: f('subscription_cancel][enabled') === 'true', mode: f('subscription_cancel][mode') ?? 'at_period_end', proration_behavior: f('subscription_cancel][proration_behavior') ?? 'none' },
        customer_update: { enabled: f('customer_update][enabled') === 'true' },
        subscription_update: { enabled: f('subscription_update][enabled') === 'true' },
      };
      c.default_return_url = form.get('default_return_url');
      c.business_profile = { headline: form.get('business_profile[headline]') };
      return c;
    };
    if (req.method === 'POST' && url.pathname === '/v1/billing_portal/configurations') {
      const c = portalForm({ id: id('bpc'), object: 'billing_portal.configuration', livemode: LIVE, active: true, is_default: false, metadata: { flowship: form.get('metadata[flowship]') ?? undefined } });
      s.portalConfigurations.push(c);
      return json(res, 200, c);
    }
    const bpcMatch = /^\/v1\/billing_portal\/configurations\/([^/]+)$/.exec(url.pathname);
    if (req.method === 'POST' && bpcMatch) {
      const c = s.portalConfigurations.find((x) => x.id === decodeURIComponent(bpcMatch[1]));
      return c ? json(res, 200, portalForm(c)) : json(res, 404, { error: { message: 'No such configuration.' } });
    }
    if (req.method === 'GET' && url.pathname === '/v1/webhook_endpoints') {
      return json(res, 200, { object: 'list', data: s.webhookEndpoints, has_more: false });
    }
    if (req.method === 'POST' && url.pathname === '/v1/webhook_endpoints') {
      const events = [...form.entries()].filter(([k]) => k.startsWith('enabled_events[')).map(([, v]) => v);
      const made = { id: id('we'), object: 'webhook_endpoint', livemode: LIVE, url: form.get('url'), enabled_events: events, api_version: form.get('api_version'), status: 'enabled', description: form.get('description'), metadata: { flowship: form.get('metadata[flowship]') ?? undefined } };
      // Stripe returns the signing secret once, when the endpoint is made; a list never shows it.
      const secret = `whsec_standin${randomBytes(16).toString('hex')}`;
      s.webhookEndpoints.push(made);
      s.webhookSecrets.set(made.id, secret);
      return json(res, 200, { ...made, secret });
    }
    const dpMatch = /^\/v1\/disputes\/([^/]+)$/.exec(url.pathname);
    if (req.method === 'GET' && dpMatch) {
      const dp = s.disputes.get(decodeURIComponent(dpMatch[1]));
      return dp ? json(res, 200, dp) : json(res, 404, { error: { code: 'resource_missing', message: 'No such dispute.' } });
    }
    const cusMatch = /^\/v1\/customers\/([^/]+)$/.exec(url.pathname);
    if (req.method === 'GET' && cusMatch) {
      const id = decodeURIComponent(cusMatch[1]);
      if (s.deletedCustomers.has(id)) return json(res, 200, { id, object: 'customer', deleted: true });
      const c = s.customers.get(id);
      return c ? json(res, 200, c) : json(res, 404, { error: { code: 'resource_missing', message: `No such customer: '${id}'` } });
    }
    const chMatch = /^\/v1\/charges\/([^/]+)$/.exec(url.pathname);
    if (req.method === 'GET' && chMatch) {
      const ch = s.charges.get(decodeURIComponent(chMatch[1]));
      return ch ? json(res, 200, ch) : json(res, 404, { error: { message: 'No such charge.' } });
    }
    json(res, 404, { error: { message: 'Not in the stand-in.' } });
  });

  return Object.assign(s, srv, {
    secretKey,
    // A test-mode service may take the stand-in's address as a setting; a live one takes it only as a parameter (startAll).
    env: { STRIPE_SECRET_KEY: secretKey, ...(LIVE ? {} : { STRIPE_API_BASE: srv.url }), STRIPE_PRICE_ID: LIVE ? 'price_live_premium' : 'price_test_premium' },
    /** The customer pays: a subscription starts, and Stripe sends its events. */
    completeCheckout(sessionId) {
      const cs = s.sessions.get(sessionId);
      if (!cs.customer) {
        // Subscription mode makes the customer when none was given (Managed Payments, no customer up front).
        const c = { id: id('cus'), object: 'customer', livemode: LIVE, metadata: {} };
        s.customers.set(c.id, c);
        cs.customer = c.id;
      }
      const sub = { id: id('sub'), object: 'subscription', livemode: LIVE, customer: cs.customer, status: 'active', metadata: cs.subscription_metadata, items: period() };
      s.subscriptions.set(sub.id, sub);
      Object.assign(cs, { status: 'complete', payment_status: 'paid', subscription: sub.id });
      return [event('checkout.session.completed', cs), event('customer.subscription.created', sub)];
    },
    /** Many other open sessions (other accounts), so a search for one account's session has to page. */
    otherSessions(count) {
      for (let i = 0; i < count; i++) {
        const cs = { id: id(LIVE ? 'cs_live' : 'cs_test'), object: 'checkout.session', livemode: LIVE, mode: 'subscription', status: 'open', created: Math.floor(clock.now() / 1000), client_reference_id: `acct_${'0'.repeat(31)}${i % 10}`, metadata: {}, subscription: null };
        cs.url = `https://checkout.stripe.test/c/pay/${cs.id}`;
        s.sessions.set(cs.id, cs);
      }
    },
    /** A second subscription for the same customer (as two paid tabs would have made). */
    /** The customer pays with a delayed method (a bank debit): the subscription waits, the payment is processing. */
    startProcessing(sessionId) {
      const cs = s.sessions.get(sessionId);
      const sub = { id: id('sub'), object: 'subscription', livemode: LIVE, customer: cs.customer, status: 'incomplete', metadata: cs.subscription_metadata, items: period() };
      s.subscriptions.set(sub.id, sub);
      const pi = { id: id('pi'), object: 'payment_intent', livemode: LIVE, customer: cs.customer, status: 'processing' };
      s.paymentIntents.set(sub.id, pi);
      Object.assign(cs, { status: 'complete', payment_status: 'unpaid', subscription: sub.id });
      return [event('checkout.session.completed', cs), event('customer.subscription.created', sub), event('payment_intent.processing', pi)];
    },
    /** The delayed payment clears. */
    paymentSucceeded(subId) {
      const sub = s.subscriptions.get(subId);
      const pi = s.paymentIntents.get(subId);
      pi.status = 'succeeded';
      sub.status = 'active';
      return [event('payment_intent.succeeded', pi), event('invoice.paid', { id: id('in'), object: 'invoice', subscription: subId }), event('customer.subscription.updated', sub)];
    },
    /**
     * The card holder's bank asks them to confirm the first payment (3D Secure):
     * the subscription waits as incomplete, its payment requires_action, and
     * Stripe sends invoice.payment_failed for it (as it does for this case).
     */
    startConfirming(sessionId) {
      const cs = s.sessions.get(sessionId);
      const sub = { id: id('sub'), object: 'subscription', livemode: LIVE, customer: cs.customer, status: 'incomplete', metadata: cs.subscription_metadata, items: period() };
      s.subscriptions.set(sub.id, sub);
      const pi = { id: id('pi'), object: 'payment_intent', livemode: LIVE, customer: cs.customer, status: 'requires_action' };
      s.paymentIntents.set(sub.id, pi);
      Object.assign(cs, { status: 'complete', payment_status: 'unpaid', subscription: sub.id });
      // The first invoice stays open while the bank waits for the card holder.
      return [event('checkout.session.completed', cs), event('customer.subscription.created', sub), event('invoice.payment_failed', invoice(sub, 'subscription_create', 'open'))];
    },
    /** The card holder never confirms: Stripe ends the subscription by itself after about a day. */
    expireIncomplete(subId) {
      const sub = s.subscriptions.get(subId);
      const pi = s.paymentIntents.get(subId);
      if (pi) pi.status = 'canceled';
      sub.status = 'incomplete_expired';
      return event('customer.subscription.updated', sub);
    },
    /** The delayed first payment fails, as Checkout reports it. */
    asyncPaymentFailed(sessionId) {
      const cs = s.sessions.get(sessionId);
      const pi = s.paymentIntents.get(cs.subscription);
      pi.status = 'requires_payment_method';
      return event('checkout.session.async_payment_failed', cs);
    },
    /** The delayed payment fails. */
    paymentFailed(subId) {
      const pi = s.paymentIntents.get(subId);
      pi.status = 'requires_payment_method';
      return [event('payment_intent.payment_failed', pi), event('invoice.payment_failed', { id: id('in'), object: 'invoice', subscription: subId })];
    },
    /** The customer is deleted in the Stripe dashboard (subscriptions end with it). */
    deleteCustomer(id) {
      s.deletedCustomers.add(id);
      s.customers.delete(id);
      for (const sub of s.subscriptions.values()) if (sub.customer === id) sub.status = 'canceled';
    },
    /** A dispute on the customer's payment, closed with `status` ('lost' or 'won'). Stripe keeps it; the event carries a copy. */
    dispute(customer, status) {
      const charge = { id: id('ch'), object: 'charge', livemode: LIVE, customer };
      s.charges.set(charge.id, charge);
      const dp = { id: id('dp'), object: 'dispute', livemode: LIVE, charge: charge.id, status };
      s.disputes.set(dp.id, dp);
      return event('charge.dispute.closed', dp);
    },
    /** A charge of the customer (a payment), for a dispute that Stripe does not have. */
    charge(customer) {
      const charge = { id: id('ch'), object: 'charge', livemode: LIVE, customer };
      s.charges.set(charge.id, charge);
      return charge;
    },
    /** The owner saves the customer portal settings in the dashboard. */
    savePortal({ cancel = true, paymentMethod = true } = {}) {
      s.portalConfigurations.push({ id: id('bpc'), object: 'billing_portal.configuration', livemode: LIVE, active: true, is_default: true, features: { subscription_cancel: { enabled: cancel }, payment_method_update: { enabled: paymentMethod } } });
    },
    /** A webhook endpoint as the dashboard lists it (no signing secret: Stripe shows that only once). */
    addWebhookEndpoint({ url, events, apiVersion = STRIPE_API_VERSION, status = 'enabled' }) {
      s.webhookEndpoints.push({ id: id('we'), object: 'webhook_endpoint', livemode: LIVE, url, enabled_events: events, api_version: apiVersion, status });
    },
    refund(customer) {
      return event('charge.refunded', { id: id('ch'), object: 'charge', customer, refunded: true });
    },
    addSubscription(customer, metadata = {}) {
      const sub = { id: id('sub'), object: 'subscription', livemode: LIVE, customer, status: 'active', metadata, items: period() };
      s.subscriptions.set(sub.id, sub);
      return [event('customer.subscription.created', sub), sub];
    },
    /** The renewal fails: a new period starts now, its invoice is not paid, and the subscription goes past due. */
    renewalFails(subId) {
      const sub = s.subscriptions.get(subId);
      sub.items = period();
      sub.status = 'past_due';
      return [event('invoice.payment_failed', invoice(sub, 'subscription_cycle', 'open')), event('customer.subscription.updated', sub)];
    },
    /** A later try (or the customer, with a new card) pays the renewal's invoice. */
    renewalPaid(subId) {
      const sub = s.subscriptions.get(subId);
      const inv = openInvoiceOf(subId) ?? invoice(sub, 'subscription_cycle', 'open');
      inv.status = 'paid';
      if (sub.status === 'past_due' || sub.status === 'unpaid') sub.status = 'active';
      return [event('invoice.paid', inv), event('customer.subscription.updated', sub)];
    },
    /** The owner (or a rule) marks the subscription's unpaid invoice uncollectible. */
    invoiceUncollectible(subId) {
      const inv = openInvoiceOf(subId);
      inv.status = 'uncollectible';
      return inv;
    },
    setStatus(subId, status) {
      const sub = s.subscriptions.get(subId);
      sub.status = status;
      return event(status === 'canceled' ? 'customer.subscription.deleted' : 'customer.subscription.updated', sub);
    },
    event,
  });
}

/** Sends a signed event to the service, as Stripe would. */
export async function deliver(serviceUrl, event, secret, { timestamp, tamper } = {}) {
  const payload = JSON.stringify(event);
  const header = signPayload(payload, secret, timestamp);
  const res = await fetch(`${serviceUrl}/stripe/webhook`, { method: 'POST', headers: { 'content-type': 'application/json', 'stripe-signature': header }, body: tamper ? payload.replace('"active"', '"trialing"') : payload });
  return { status: res.status, body: await res.json() };
}

/* ------------------------------------------------------------ model provider */

export async function fakeUpstream() {
  // mode: 'ok' answers; 'hang' never answers; 'headers' sends headers then holds;
  // 'break' sends headers and one chunk, then drops the connection.
  const u = { received: [], usage: { prompt_tokens: 1200, completion_tokens: 150 }, status: 200, mode: 'ok', closed: 0, open: new Set() };
  /** Resolves when the stand-in has received `count` requests in total (gives up after `ms`). */
  u.receivedCount = (count, ms = 5000) =>
    new Promise((resolve, reject) => {
      const deadline = Date.now() + ms;
      const tick = () => (u.received.length >= count ? resolve() : Date.now() > deadline ? reject(new Error('the provider stand-in got no request')) : setTimeout(tick, 5));
      tick();
    });
  /** Ends every held response. */
  u.release = () => {
    for (const r of u.open) r.destroy();
    u.open.clear();
  };
  const srv = await listen(async (req, res) => {
    const text = await body(req);
    u.received.push({ path: new URL(req.url, 'http://x').pathname, auth: req.headers.authorization, text });
    res.on('close', () => {
      u.closed += 1;
    });
    if (u.mode === 'hang') {
      u.open.add(res);
      return;
    }
    if (u.mode === 'headers') {
      res.writeHead(200, { 'content-type': 'text/event-stream' });
      res.write(': held\n\n');
      u.open.add(res);
      return;
    }
    if (u.mode === 'break') {
      res.writeHead(200, { 'content-type': 'text/event-stream' });
      res.write(`data: ${JSON.stringify({ id: 'c1', object: 'chat.completion.chunk', choices: [{ index: 0, delta: { content: 'Hi' } }] })}\n\n`);
      setTimeout(() => res.destroy(), 20);
      return;
    }
    const path = new URL(req.url, 'http://x').pathname;
    // `statusOf` answers one provider's path ('chat/completions', 'messages', 'responses') with its own status.
    const status = u.statusOf?.[path.split('/').at(-1) === 'completions' ? 'chat/completions' : path.split('/').at(-1)] ?? u.status;
    if (status !== 200) return json(res, status, { error: { message: 'Insufficient credits: this account has $3.21 left on key sk-or-v1-secret.' } });
    const parsed = JSON.parse(text);
    // Anthropic's Messages API, as a stand-in: its own events and usage (input without the cached part).
    if (path.endsWith('/messages')) {
      const usage = u.anthropicUsage ?? { input_tokens: u.usage.prompt_tokens, output_tokens: u.usage.completion_tokens, cache_read_input_tokens: 0, cache_creation_input_tokens: 0 };
      if (parsed.stream) {
        res.writeHead(200, { 'content-type': 'text/event-stream' });
        const ev = (type, data) => res.write(`event: ${type}\ndata: ${JSON.stringify({ type, ...data })}\n\n`);
        ev('message_start', { message: { id: 'msg_1', type: 'message', role: 'assistant', model: parsed.model, content: [], usage: { ...usage, output_tokens: 1 } } });
        ev('content_block_start', { index: 0, content_block: { type: 'text', text: '' } });
        ev('content_block_delta', { index: 0, delta: { type: 'text_delta', text: 'Hi' } });
        ev('content_block_stop', { index: 0 });
        ev('content_block_start', { index: 1, content_block: { type: 'tool_use', id: 'toolu_1', name: 'click', input: {} } });
        ev('content_block_delta', { index: 1, delta: { type: 'input_json_delta', partial_json: '{"x":' } });
        ev('content_block_delta', { index: 1, delta: { type: 'input_json_delta', partial_json: '1}' } });
        ev('content_block_stop', { index: 1 });
        ev('message_delta', { delta: { stop_reason: 'tool_use' }, usage: { output_tokens: usage.output_tokens } });
        ev('message_stop', {});
        return res.end();
      }
      return json(res, 200, { id: 'msg_1', type: 'message', role: 'assistant', model: parsed.model, content: [{ type: 'text', text: 'Done.' }], stop_reason: 'end_turn', usage });
    }
    // OpenAI's Responses API, as a stand-in.
    if (path.endsWith('/responses')) {
      const usage = u.responsesUsage ?? { input_tokens: u.usage.prompt_tokens, input_tokens_details: { cached_tokens: 0, cache_write_tokens: 0 }, output_tokens: u.usage.completion_tokens, total_tokens: u.usage.prompt_tokens + u.usage.completion_tokens };
      const done = { id: 'resp_1', object: 'response', status: 'completed', model: parsed.model, output: [{ type: 'message', role: 'assistant', content: [{ type: 'output_text', text: 'Done.' }] }], usage };
      if (parsed.stream) {
        res.writeHead(200, { 'content-type': 'text/event-stream' });
        const ev = (type, data) => res.write(`event: ${type}\ndata: ${JSON.stringify({ type, ...data })}\n\n`);
        ev('response.created', { response: { id: 'resp_1', status: 'in_progress' } });
        ev('response.output_text.delta', { output_index: 0, delta: 'Hi' });
        ev('response.output_item.added', { output_index: 1, item: { type: 'function_call', call_id: 'call_1', name: 'click', arguments: '' } });
        ev('response.function_call_arguments.delta', { output_index: 1, delta: '{"x":1}' });
        ev('response.completed', { response: { ...done, output: [] } });
        return res.end();
      }
      return json(res, 200, done);
    }
    if (parsed.stream) {
      res.writeHead(200, { 'content-type': 'text/event-stream' });
      res.write(`data: ${JSON.stringify({ id: 'c1', object: 'chat.completion.chunk', model: parsed.model, choices: [{ index: 0, delta: { content: 'Hi' } }] })}\n\n`);
      res.write(`data: ${JSON.stringify({ id: 'c1', object: 'chat.completion.chunk', model: parsed.model, choices: [], usage: u.usage })}\n\n`);
      res.end('data: [DONE]\n\n');
      return;
    }
    json(res, 200, { id: 'c1', object: 'chat.completion', model: parsed.model, choices: [{ index: 0, message: { role: 'assistant', content: 'Done.' }, finish_reason: 'stop' }], usage: u.usage });
  });
  return Object.assign(u, srv, {
    close: () => {
      u.release();
      srv.server.closeAllConnections();
      return new Promise((r) => srv.server.close(r));
    },
    env: { UPSTREAM_BASE_URL: srv.url, UPSTREAM_API_KEY: 'upstream-test-key' },
  });
}

/* ------------------------------------------------------------ the database's door */

/** Stand-ins for the door's public key, the service's token and the owner's token (never real ones). */
export const DOOR_KEY = 'sb_publishable_standin';
export const DOOR_TOKEN = 'door-token-standin-0123456789abcdef0123456789';
export const OWNER_TOKEN = 'owner-token-standin-0123456789abcdef012345678';

/**
 * The ops each role may run, read from the SQL (flowship.role_ops), so the stand-in can never drift from the
 * database: { service: [...], owner: [...] }. The "test" role may run every op.
 */
export function roleOps() {
  // The files run in order, and each definition replaces the one before: the last file that defines it wins, as in the database.
  const dir = join(here, '..', 'sql');
  const files = readdirSync(dir).filter((f) => /^\d{3}_.*\.sql$/.test(f)).sort();
  const defining = files.map((f) => readFileSync(join(dir, f), 'utf8')).filter((sql) => /create or replace function flowship\.role_ops/.test(sql));
  const sql = defining.at(-1);
  const body = /create or replace function flowship\.role_ops[\s\S]*?\$\$([\s\S]*?)\$\$/.exec(sql)[1];
  const out = {};
  for (const m of body.matchAll(/when '(\w+)' then array\[([^\]]*)\]/g)) out[m[1]] = [...m[2].matchAll(/'([a-z_]+)'/g)].map((x) => x[1]);
  return out;
}
const ROLE_OPS = roleOps();

/**
 * A local stand-in of the database's one door (services/cloud/sql/001_storage.sql):
 * POST /rest/v1/rpc/flowship_rpc with {op, args}, the public key in `apikey`
 * and the service's token in `x-flowship-token`. It answers as PostgREST does
 * (403 PT403, 404 PT404, 400 PT400, 409 with code 23505) and runs every op on
 * `store` (a SQLite store), so the remote store can be tested against it.
 * `calls` lists the ops in order; `failNext[op] = status` makes the next call
 * of that op fail; every op in `down` fails with 503 until removed; `hold = ms`
 * delays every answer. Each token has a role, as in flowship.service_tokens:
 * `token` has `role` ('test' runs every op), and `tokens` adds more
 * ({ token: role }); an op outside the role's list (roleOps) answers 403 and is
 * listed in `refused`.
 */
export async function fakeDoor({ store, key = DOOR_KEY, token = DOOR_TOKEN, role = 'test', tokens = {} } = {}) {
  // gates: op -> a promise; a call of that op waits for it before it is run (a test holds a step open).
  const door = { calls: [], seen: [], refused: [], failNext: {}, down: new Set(), hold: 0, gates: new Map() };
  const roles = { [token]: role, ...tokens };
  const byOp = Object.fromEntries(Object.entries(OPS).map(([method, spec]) => [spec.op, { method, spec }]));
  const srv = await listen(async (req, res) => {
    const url = new URL(req.url, 'http://x');
    const raw = await body(req);
    door.seen.push({ path: url.pathname, apikey: req.headers.apikey ?? null, token: req.headers['x-flowship-token'] ?? null, body: raw });
    if (req.method !== 'POST' || url.pathname !== '/rest/v1/rpc/flowship_rpc') return json(res, 404, { code: 'PGRST202', message: 'Not found.' });
    if (req.headers.apikey !== key) return json(res, 401, { message: 'Invalid API key' });
    const tokenRole = roles[req.headers['x-flowship-token']];
    if (!tokenRole) return json(res, 403, { code: 'PT403', message: 'not allowed' });
    let call;
    try {
      call = JSON.parse(raw || '{}');
    } catch {
      return json(res, 400, { code: 'PT400', message: 'bad arguments' });
    }
    const entry = byOp[call.op];
    if (!entry) return json(res, 404, { code: 'PT404', message: 'unknown operation' });
    if (tokenRole !== 'test' && !(ROLE_OPS[tokenRole] ?? []).includes(call.op)) {
      door.refused.push({ role: tokenRole, op: call.op });
      return json(res, 403, { code: 'PT403', message: 'not allowed' });
    }
    door.calls.push(call.op);
    if (door.gates.has(call.op)) await door.gates.get(call.op);
    if (door.hold) await new Promise((r) => setTimeout(r, door.hold));
    if (door.down.has(call.op)) return json(res, 503, { code: 'XX000', message: 'stand-in failure' });
    if (door.failNext[call.op]) {
      const status = door.failNext[call.op];
      delete door.failNext[call.op];
      return json(res, status, { code: 'XX000', message: 'stand-in failure' });
    }
    try {
      const out = await store[entry.method](...entry.spec.fromArgs(call.args ?? {}));
      return json(res, 200, entry.spec.wire ? entry.spec.wire(out) : (out ?? null));
    } catch (error) {
      if (error instanceof StorageConflict) return json(res, 409, { code: '23505', message: 'duplicate key value' });
      return json(res, 400, { code: 'PT400', message: 'bad arguments' });
    }
  });
  return Object.assign(door, srv, { key, token, close: () => (srv.server.closeAllConnections(), srv.close()) });
}

/* ------------------------------------------------------------ the service */

/** brand.json's "models" block, as the repository has it. */
export function brandModels() {
  return JSON.parse(readFileSync(join(here, '..', '..', '..', 'brand.json'), 'utf8')).models;
}

/**
 * brand.json's Premium names with the route's upstream host set to the
 * stand-in's: the models and the companies as written, so the service's start
 * check passes against the local provider (no OpenRouter pin is sent to it).
 */
export function standInNames(upstreamUrl, models = brandModels()) {
  const host = new URL(upstreamUrl).host;
  const routes = models.premiumRoute.routes.map((r) => ({ ...r, route: r.route.map((s) => (s.host ? { company: s.company, host } : s)) }));
  return namesFrom({ ...models, premiumRoute: { routes } });
}

export const WEBHOOK_SECRET = 'whsec_test_standin';
/** The live-mode service's signing secret in the tests (a stand-in, in Stripe's form). */
export const LIVE_WEBHOOK_SECRET = 'whsec_live_standin';
/** The public address a live-mode service runs at in the tests. Nothing is sent there: it maps to the local listener. */
export const LIVE_PUBLIC_URL = 'https://cloud.flowship.example';
/** The portal configuration a live-mode service uses in the tests (in the stand-in). */
export const LIVE_PORTAL_CONFIGURATION = 'bpc_live_standin';
/** The site's address for a live-mode service in the tests. */
export const LIVE_SITE_URL = 'https://flowship.example';

/**
 * Starts the service against the stand-ins. Returns everything a test needs.
 * `mode: 'live'` runs it as production would (STRIPE_LIVE=yes, a live stand-in
 * key, a public https address, Stripe's form of signing secret, a database
 * file) against the live-mode Stripe stand-in. Nothing reaches Stripe.
 */
export async function startAll(extraEnv = {}, { dbPath, mode = 'test', storage = 'sqlite', names: given, log: givenLog, providers = 'openrouter' } = {}) {
  const live = mode === 'live';
  const tmp = live && !dbPath ? mkdtempSync(join(tmpdir(), 'flowship-live-')) : null;
  const path = dbPath ?? (tmp ? join(tmp, 'cloud.sqlite') : ':memory:');
  const clock = fakeClock();
  const google = await fakeGoogle({ clock });
  const stripe = await fakeStripe({ clock, mode });
  // The portal configuration the setup command makes (live mode needs one).
  if (live) stripe.portalConfigurations.push({ id: LIVE_PORTAL_CONFIGURATION, object: 'billing_portal.configuration', livemode: true, active: true, is_default: false, metadata: { flowship: 'premium' }, features: {} });
  const upstream = await fakeUpstream();
  const holder = {};
  const srv = await listen((req, res) => holder.handler(req, res));
  const webhookSecret = live ? LIVE_WEBHOOK_SECRET : WEBHOOK_SECRET;
  const env = {
    PUBLIC_URL: live ? LIVE_PUBLIC_URL : srv.url,
    SITE_URL: 'http://localhost:4321',
    SESSION_SECRET: live ? 'session-secret-for-tests-in-live-mode-00' : 'session-secret-for-tests',
    STRIPE_WEBHOOK_SECRET: webhookSecret,
    ...(live ? { STRIPE_LIVE: 'yes', DATABASE_PATH: path, SITE_URL: LIVE_SITE_URL, ALLOWED_ORIGINS: LIVE_SITE_URL, STRIPE_PORTAL_CONFIGURATION: LIVE_PORTAL_CONFIGURATION } : {}),
    // Tests sign in many times from one address; the limits get their own tests.
    LIMIT_SIGN_IN_STARTS: '1000',
    LIMIT_NEW_ACCOUNTS: '1000',
    LIMIT_CHECKOUTS: '1000',
    ...google.env,
    ...stripe.env,
    ...upstream.env,
    // `providers: 'all'`: Anthropic and OpenAI too, each at the same local stand-in (it answers each one's own API).
    ...(providers === 'all' ? { ANTHROPIC_BASE_URL: upstream.url, ANTHROPIC_KEY: 'anthropic-test-key', OPENAI_BASE_URL: upstream.url, OPENAI_KEY: 'openai-test-key' } : {}),
    ...extraEnv,
  };
  const config = loadConfig(env);
  const db = openDb(path);
  // The service's storage: the SQLite store, or the remote store through a local stand-in of the door
  // over the same database (the tests look into `db` either way).
  // The service's token may run only the service's ops; the owner's (the grant command, the report) only the owner's.
  const door = storage === 'remote' ? await fakeDoor({ store: sqliteStore(db), role: 'service', tokens: { [OWNER_TOKEN]: 'owner' } }) : null;
  // What the service logs, for the tests that check a log never holds a value it must not.
  const logs = [];
  const log = (line) => {
    logs.push(line);
    givenLog?.(line);
  };
  const store = door ? remoteStore({ url: door.url, key: door.key, token: door.token }) : sqliteStore(db);
  /** The store as the owner's commands reach it (the owner's token through the door). */
  const ownerStore = door ? remoteStore({ url: door.url, key: door.key, token: OWNER_TOKEN }) : store;
  const snapshot = loadSnapshot(join(here, '..', 'pricing'));
  // A live service gets the stand-in's address as a parameter: live mode refuses it as a setting.
  const stripeApi = live ? stripe.url : undefined;
  // `names: null` runs it as without brand.json; a function gets the stand-in provider's address.
  const names = given === undefined ? standInNames(upstream.url) : typeof given === 'function' ? given(upstream.url) : given;
  const photos = photoStandIn();
  const service = createService({ config, store, snapshot, now: clock.now, sleep: clock.sleep, stripeApi, log, names, photoFetch: photos.fetch });
  await service.ready;
  holder.handler = service.handler;
  return {
    /** Starts a second copy of the service on the same database, as after a restart. */
    restart: () => createService({ config, store: sqliteStore(openDb(path)), snapshot, now: clock.now, sleep: clock.sleep, stripeApi, names, log, photoFetch: photos.fetch }),
    photos,
    dbPath: path,
    mode,
    webhookSecret,
    url: srv.url,
    /** An address the service gave out (its PUBLIC_URL), as the local listener the tests can reach. */
    local: (address) => (address.startsWith(config.publicUrl) ? srv.url + address.slice(config.publicUrl.length) : address),
    clock,
    google,
    stripe,
    upstream,
    service,
    db,
    store,
    ownerStore,
    door,
    logs,
    config,
    snapshot,
    close: async () => {
      srv.server.closeAllConnections();
      await Promise.all([srv.close(), google.close(), stripe.close(), upstream.close()]);
      if (door) await door.close();
      db.close();
      if (tmp) rmSync(tmp, { recursive: true, force: true });
    },
  };
}

/* ------------------------------------------------------------ a browser and the app */

/** Follows one redirect hop with a cookie jar, like a browser would. */
export async function hop(url, jar = new Map()) {
  const cookie = [...jar].map(([k, v]) => `${k}=${v}`).join('; ');
  const res = await fetch(url, { redirect: 'manual', headers: cookie ? { cookie } : {} });
  for (const line of res.headers.getSetCookie()) {
    const [pair] = line.split(';');
    const at = pair.indexOf('=');
    const name = pair.slice(0, at);
    const value = decodeURIComponent(pair.slice(at + 1));
    if (/Max-Age=0/.test(line)) jar.delete(name);
    else jar.set(name, value);
  }
  return { status: res.status, location: res.headers.get('location'), jar, text: res.status === 302 ? '' : await res.text() };
}

/** Signs in the way the desktop app does: loopback redirect, then the PKCE exchange. */
export async function appSignIn(env, { sub = '1000001' } = {}) {
  env.google.nextSub = sub;
  const verifier = 'app-verifier-'.padEnd(64, 'x');
  const challenge = createHash('sha256').update(verifier).digest('base64url');
  const appState = 'appstate-0123456789abcdef';
  const jar = new Map();
  const start = await hop(`${env.url}/auth/google/start?client=app&port=53682&state=${appState}&challenge=${challenge}`, jar);
  const consent = await hop(start.location, jar);
  const back = await hop(env.local ? env.local(consent.location) : consent.location, jar);
  const loop = new URL(back.location);
  if (loop.searchParams.get('error')) return { error: loop.searchParams.get('error'), loop };
  const res = await fetch(`${env.url}/auth/app/exchange`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ code: loop.searchParams.get('code'), verifier }) });
  const out = await res.json();
  return { token: out.token, loop, appState, verifier, code: loop.searchParams.get('code') };
}

/** Signs in and buys Premium against the stand-ins. Returns the app's token. */
export async function premiumAccount(env, sub = '2000002') {
  const { token } = await appSignIn(env, { sub });
  const res = await fetch(`${env.url}/billing/checkout`, { method: 'POST', headers: { authorization: `Bearer ${token}` } });
  const { url } = await res.json();
  const sessionId = url.split('/').pop();
  for (const e of env.stripe.completeCheckout(sessionId)) await deliver(env.url, e, env.webhookSecret ?? WEBHOOK_SECRET, { timestamp: Math.floor(env.clock.now() / 1000) });
  return token;
}

export const authed = (token) => ({ authorization: `Bearer ${token}`, 'content-type': 'application/json' });
