#!/usr/bin/env node
// Stripe live mode: sets up and checks what Stripe must hold before Premium is
// sold, and says what is still missing. Run it once, where the live key
// already is (the host's shell, with its secret settings), never with a key
// typed in, after the webhook endpoint exists (owner steps, Going live):
//   STRIPE_LIVE=yes node services/cloud/scripts/stripe-live-setup.mjs
// It needs STRIPE_SECRET_KEY (sk_live_ or rk_live_), STRIPE_LIVE=yes,
// PUBLIC_URL (the service's public https address) and SITE_URL (the site's,
// where the portal sends the customer back). STRIPE_PRODUCT_TAX_CODE changes
// the product's tax code (default txcd_10103000, SaaS for personal use).
//
// What it does, after one "yes" for everything it creates or changes:
//   1. The product "FlowShip Premium", with the tax code (Managed Payments and
//      Stripe Tax need it), and its $12.00 monthly price (lookup key
//      flowship_premium_monthly), tax added on top (exclusive), which Stripe
//      cannot change later.
//   2. The customer portal configuration "Manage plan" opens: invoice history,
//      card update, cancel at the end of the period.
//   3. The webhook endpoint at <PUBLIC_URL>/stripe/webhook, with every event
//      the service handles and the pinned API version: checked when one
//      exists; created when none does and --secret-file <path> is given. Its
//      signing secret is written only to that file (made 0600; refused when
//      the file exists) and never printed. Without --secret-file nothing is
//      created and the endpoint is named as missing.
//   4. Prints STRIPE_PRICE_ID and STRIPE_PORTAL_CONFIGURATION, and what is
//      still missing.
// It never creates a customer, a subscription or a charge (it may call only
// the calls in SETUP_CALLS), and it never prints a key or a signing secret.

import { createInterface } from 'node:readline/promises';
import { existsSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { DEFAULT_PRODUCT_TAX_CODE, STRIPE_API, STRIPE_API_VERSION, isLiveStripeKey, isPublicHttpsUrl } from '../src/config.mjs';
import { PLAN } from '../src/plan.mjs';
import { WEBHOOK_EVENTS, allowedCall, stripeClient } from '../src/stripe.mjs';

export const LOOKUP_KEY = 'flowship_premium_monthly';
export const PRODUCT_NAME = 'FlowShip Premium';
/** The price, in cents, from the plan (services/cloud/src/plan.mjs). */
export const PRICE_CENTS = Math.round(PLAN.priceUsd * 100);

/**
 * Every Stripe call this command may make, with the permission a restricted
 * key needs for it (as LIVE_CALLS in stripe.mjs). Anything else is refused
 * before it is sent: no customer, subscription, payment or charge.
 */
export const SETUP_CALLS = [
  ['GET', '/v1/prices', 'Prices', 'read'],
  ['POST', '/v1/prices', 'Prices', 'write'],
  ['GET', '/v1/products', 'Products', 'read'],
  ['POST', '/v1/products', 'Products', 'write'],
  ['POST', '/v1/products/:id', 'Products', 'write'],
  ['GET', '/v1/billing_portal/configurations', 'Customer portal', 'read'],
  ['POST', '/v1/billing_portal/configurations', 'Customer portal', 'write'],
  ['POST', '/v1/billing_portal/configurations/:id', 'Customer portal', 'write'],
  ['GET', '/v1/webhook_endpoints', 'Webhook Endpoints', 'read'],
  ['POST', '/v1/webhook_endpoints', 'Webhook Endpoints', 'write'],
];

/** Writes the webhook endpoint's signing secret to a new file only this user can read; refuses a file that exists. */
export function writeSecretFile(path, secret) {
  writeFileSync(path, `${secret}\n`, { flag: 'wx', mode: 0o600 });
}

/** What "Manage plan" offers: invoices, card update, cancel at the end of the period. Nothing else. */
export function portalSettings(siteUrl) {
  return {
    business_profile: { headline: PRODUCT_NAME },
    default_return_url: `${siteUrl.replace(/\/$/, '')}/#pricing`,
    features: {
      invoice_history: { enabled: true },
      payment_method_update: { enabled: true },
      subscription_cancel: { enabled: true, mode: 'at_period_end', proration_behavior: 'none' },
      customer_update: { enabled: false },
      subscription_update: { enabled: false },
    },
  };
}

/** True when a portal configuration in Stripe offers exactly what portalSettings asks. */
function portalMatches(c, wanted) {
  const f = c.features ?? {};
  const w = wanted.features;
  return (
    c.active !== false &&
    c.default_return_url === wanted.default_return_url &&
    f.invoice_history?.enabled === true &&
    f.payment_method_update?.enabled === true &&
    f.subscription_cancel?.enabled === true &&
    f.subscription_cancel?.mode === w.subscription_cancel.mode &&
    f.customer_update?.enabled !== true &&
    f.subscription_update?.enabled !== true
  );
}

/** The client, limited to SETUP_CALLS. */
export function setupClient(client) {
  return {
    request(method, path, params, opts) {
      if (!allowedCall(SETUP_CALLS, method, path)) throw new Error(`The setup command never calls ${method} ${path}.`);
      return client.request(method, path, params, opts);
    },
  };
}

/** Every item of a Stripe list, page by page. */
async function all(client, path, params) {
  const out = [];
  let after;
  for (;;) {
    const page = await client.request('GET', path, { ...params, limit: 100, starting_after: after });
    const data = page.data ?? [];
    out.push(...data);
    if (!page.has_more || !data.length) return out;
    after = data[data.length - 1].id;
  }
}

const dollars = (cents) => `$${(cents / 100).toFixed(2)}`;
const isPremiumPrice = (p) => p.currency === 'usd' && p.unit_amount === PRICE_CENTS && p.recurring?.interval === 'month' && (p.recurring?.interval_count ?? 1) === 1;

/**
 * The setup. `client` is a live-mode Stripe client, `publicUrl` the service's
 * address, `siteUrl` the site's, `taxCode` the product's tax code,
 * `ask(question)` returns the answer typed, `log(line)` prints. It reads first,
 * asks once for everything it would create or change, then does it.
 * Returns { priceId, portalConfiguration, missing: [sentence], created: [what] }.
 */
export async function liveSetup({ client, publicUrl, siteUrl, taxCode = DEFAULT_PRODUCT_TAX_CODE, ask, log = () => {}, secretFile = null, writeSecret = writeSecretFile }) {
  const s = setupClient(client);
  const missing = [];
  const created = [];
  const plan = [];

  // 1. What Stripe holds now.
  const prices = await all(s, '/v1/prices', { lookup_keys: [LOOKUP_KEY], active: true });
  const products = await all(s, '/v1/products', { active: true });
  let price = prices[0];
  let product = (price && products.find((p) => p.id === price.product)) ?? products.find((p) => p.metadata?.flowship === 'premium') ?? products.find((p) => p.name === PRODUCT_NAME);
  // A price under the lookup key that is not the Premium price is never changed or replaced here: the owner archives it.
  const wrongPrice = Boolean(price) && (!isPremiumPrice(price) || price.tax_behavior !== 'exclusive');
  if (price && !isPremiumPrice(price)) {
    missing.push(`The price with lookup key ${LOOKUP_KEY} is not ${dollars(PRICE_CENTS)} a month in USD. Archive it in Stripe (Product catalog) and run this again; a new price takes over the lookup key.`);
    price = undefined;
  } else if (price && price.tax_behavior !== 'exclusive') {
    missing.push(`The price ${price.id} does not add tax on top (its tax behavior is ${price.tax_behavior ?? 'unspecified'}), and Stripe cannot change that. Archive it in Stripe (Product catalog) and run this again; a new price takes over the lookup key.`);
    price = undefined;
  } else if (price) log(`Price ${price.id}: ${dollars(price.unit_amount)} a month, tax added on top, already in Stripe.`);
  else if (!wrongPrice) plan.push(`the ${dollars(PRICE_CENTS)} monthly price, tax added on top`);
  if (!product) plan.push(`the product "${PRODUCT_NAME}" with tax code ${taxCode}`);
  else if (product.tax_code !== taxCode) plan.push(`tax code ${taxCode} on the product ${product.id} (now ${product.tax_code ?? 'none'})`);

  // The webhook endpoint: read now, so creating it is part of the same one question.
  const target = `${publicUrl.replace(/\/$/, '')}/stripe/webhook`;
  const endpoints = await all(s, '/v1/webhook_endpoints', {});
  const ours = endpoints.filter((e) => e.url === target);
  const makeEndpoint = !ours.length && Boolean(secretFile);
  if (makeEndpoint && existsSync(secretFile)) {
    missing.push(`The secret file ${secretFile} exists already. Give a path to a file that does not exist yet.`);
  } else if (makeEndpoint) plan.push(`the webhook endpoint at ${target} (${WEBHOOK_EVENTS.length} events, API version ${STRIPE_API_VERSION}); its signing secret goes only to ${secretFile}`);

  const wanted = portalSettings(siteUrl);
  const portals = await all(s, '/v1/billing_portal/configurations', { active: true });
  const portal = portals.find((c) => c.metadata?.flowship === 'premium');
  if (!portal) plan.push('the customer portal configuration (invoices, card update, cancel at the end of the period)');
  else if (!portalMatches(portal, wanted)) plan.push(`the customer portal configuration ${portal.id}, back to invoices, card update and cancel at the end of the period`);
  else log(`Customer portal ${portal.id}: invoices, card update, cancel at the end of the period.`);

  // 2. One question for everything, then the changes.
  let portalId = portal?.id ?? null;
  if (plan.length) {
    log(`This creates or changes in Stripe live mode: ${plan.join('; ')}.`);
    const answer = String((await ask('Type yes to go on: ')) ?? '').trim();
    if (answer !== 'yes') {
      missing.push(`Nothing was created or changed because the answer was not yes: ${plan.join('; ')}. Run this again and type yes.`);
    } else {
      if (!product) {
        product = await s.request('POST', '/v1/products', { name: PRODUCT_NAME, description: 'FlowShip models for Agent and Flow, no key needed. Unlimited, paced after heavy use.', tax_code: taxCode, metadata: { flowship: 'premium' } }, { idempotencyKey: `flowship-premium-product-v2-${taxCode}` });
        created.push(`product ${product.id}`);
        log(`Created the product "${PRODUCT_NAME}" (${product.id}) with tax code ${taxCode}.`);
      } else if (product.tax_code !== taxCode) {
        product = await s.request('POST', `/v1/products/${encodeURIComponent(product.id)}`, { tax_code: taxCode });
        created.push(`tax code on ${product.id}`);
        log(`Set tax code ${taxCode} on the product ${product.id}.`);
      }
      if (!price && !wrongPrice) {
        price = await s.request(
          'POST',
          '/v1/prices',
          { product: product.id, currency: 'usd', unit_amount: PRICE_CENTS, recurring: { interval: 'month', interval_count: 1 }, tax_behavior: 'exclusive', lookup_key: LOOKUP_KEY, transfer_lookup_key: true, nickname: 'Premium monthly' },
          { idempotencyKey: `flowship-premium-price-v2-${product.id}` },
        );
        created.push(`price ${price.id}`);
        log(`Created the price ${price.id}: ${dollars(PRICE_CENTS)} a month, tax added on top.`);
      }
      if (!portal) {
        const made = await s.request('POST', '/v1/billing_portal/configurations', { ...wanted, metadata: { flowship: 'premium' } }, { idempotencyKey: `flowship-premium-portal-v1-${wanted.default_return_url}` });
        portalId = made.id;
        created.push(`portal configuration ${made.id}`);
        log(`Created the customer portal configuration ${made.id}.`);
      } else if (!portalMatches(portal, wanted)) {
        await s.request('POST', `/v1/billing_portal/configurations/${encodeURIComponent(portal.id)}`, wanted);
        created.push(`portal configuration ${portal.id} updated`);
        log(`Updated the customer portal configuration ${portal.id}.`);
      }
      if (makeEndpoint && !existsSync(secretFile)) {
        const made = await s.request('POST', '/v1/webhook_endpoints', { url: target, enabled_events: WEBHOOK_EVENTS, api_version: STRIPE_API_VERSION, description: 'FlowShip Premium', metadata: { flowship: 'premium' } }, { idempotencyKey: `flowship-premium-webhook-v1-${target}` });
        // The signing secret goes to the file only: never to the output, never to a log.
        writeSecret(secretFile, made.secret);
        ours.push({ ...made, secret: undefined });
        created.push(`webhook endpoint ${made.id}`);
        log(`Created the webhook endpoint ${made.id} at ${target}. Wrote its signing secret to ${secretFile} (not shown).`);
      }
    }
  }
  if (product && product.tax_code === taxCode) log(`Product ${product.id}: tax code ${taxCode}, ready for Managed Payments and Stripe Tax.`);
  else if (product) missing.push(`The product ${product.id} has no tax code ${taxCode} yet.`);

  // 3. The webhook endpoint (made above when asked for and agreed).
  if (!ours.length) {
    missing.push(`A webhook endpoint at ${target}, API version ${STRIPE_API_VERSION}, with these events: ${WEBHOOK_EVENTS.join(', ')}. Run this with --secret-file <path> to create it, or create it in the dashboard; then its signing secret goes into the host's secret settings as STRIPE_WEBHOOK_SECRET.`);
  } else {
    if (ours.length > 1) missing.push(`${ours.length} webhook endpoints point at ${target}; keep one, or every event arrives more than once.`);
    const e = ours.find((x) => x.status === 'enabled') ?? ours[0];
    if (e.status !== 'enabled') missing.push(`The webhook endpoint ${e.id} is ${e.status}. Enable it.`);
    const events = e.enabled_events ?? [];
    const lacking = events.includes('*') ? [] : WEBHOOK_EVENTS.filter((x) => !events.includes(x));
    if (lacking.length) missing.push(`The webhook endpoint ${e.id} lacks these events: ${lacking.join(', ')}.`);
    if (events.includes('*')) missing.push(`The webhook endpoint ${e.id} listens to every event. Choose only these: ${WEBHOOK_EVENTS.join(', ')}.`);
    if (e.api_version !== STRIPE_API_VERSION) missing.push(`The webhook endpoint ${e.id} uses API version ${e.api_version ?? 'the account default'}; it must be ${STRIPE_API_VERSION}. Make a new endpoint with that version (the version cannot be changed later).`);
    if (e.status === 'enabled' && !lacking.length && !events.includes('*') && e.api_version === STRIPE_API_VERSION) log(`Webhook endpoint ${e.id}: ${target}, every event, version ${STRIPE_API_VERSION}.`);
  }
  const others = endpoints.filter((e) => e.url !== target).length;
  if (others) log(`${others} other webhook endpoint${others === 1 ? '' : 's'} in this account (not checked).`);

  return { priceId: price?.id ?? null, portalConfiguration: portalId, missing, created };
}

/**
 * The command, without the process around it: checks the settings, runs the
 * setup, prints the result with `out` and `err`, and returns the exit code
 * (0 nothing missing, 3 something missing, 2 stopped before calling Stripe,
 * 1 Stripe did not answer as expected). `apiBase` is Stripe's address; only
 * the tests pass a stand-in's, and only through this parameter: the command
 * itself refuses STRIPE_API_BASE.
 */
export async function runSetup({ env, argv = [], ask, out, err, apiBase = STRIPE_API, fetchImpl = fetch, writeSecret = writeSecretFile }) {
  const key = env.STRIPE_SECRET_KEY?.trim() ?? '';
  const problems = [];
  let secretFile = null;
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === '--secret-file' && argv[i + 1]) secretFile = argv[++i];
    else problems.push(`a known argument (not ${argv[i]}); the one argument is --secret-file <path>`);
  }
  if (!isLiveStripeKey(key)) problems.push('STRIPE_SECRET_KEY, a live key (sk_live_ or rk_live_), in the host\u2019s secret settings');
  if (env.STRIPE_LIVE?.trim() !== 'yes') problems.push('STRIPE_LIVE=yes');
  if (!isPublicHttpsUrl(env.PUBLIC_URL?.trim() ?? '')) problems.push('PUBLIC_URL, the service\u2019s public https address');
  if (!isPublicHttpsUrl(env.SITE_URL?.trim() ?? '')) problems.push('SITE_URL, the site\u2019s public https address');
  // The key goes to Stripe only.
  if (env.STRIPE_API_BASE?.trim()) problems.push(`STRIPE_API_BASE unset (live mode talks only to Stripe, ${STRIPE_API})`);
  if (problems.length) {
    err(`Stopped before calling Stripe. Missing: ${problems.join('; ')}.`);
    return 2;
  }
  const client = stripeClient({ secretKey: key, apiBase, version: STRIPE_API_VERSION, mode: 'live', calls: SETUP_CALLS }, fetchImpl);
  let result;
  try {
    result = await liveSetup({ client, publicUrl: env.PUBLIC_URL.trim(), siteUrl: env.SITE_URL.trim(), taxCode: env.STRIPE_PRODUCT_TAX_CODE?.trim() || DEFAULT_PRODUCT_TAX_CODE, ask, log: out, secretFile, writeSecret });
  } catch (error) {
    // Stripe's own words stay out of the output except its status (never a key).
    err(`Stripe did not answer as expected${error?.stripeStatus ? ` (status ${error.stripeStatus})` : ''}: ${error?.code === 'wrong_mode' ? 'it answered in test mode; use the live key' : 'check the key\u2019s permissions (owner steps, Going live) and try again'}.`);
    return 1;
  }
  out('');
  if (result.priceId) out(`STRIPE_PRICE_ID=${result.priceId}`);
  if (result.portalConfiguration) out(`STRIPE_PORTAL_CONFIGURATION=${result.portalConfiguration}`);
  if (!result.missing.length) out('Nothing is missing on Stripe\u2019s side.');
  else {
    out('Still missing:');
    for (const m of result.missing) out(`- ${m}`);
  }
  return result.missing.length ? 3 : 0;
}

async function main() {
  const rl = createInterface({ input: process.stdin, output: process.stdout, terminal: false });
  const lines = rl[Symbol.asyncIterator]();
  const ask = async (question) => {
    process.stdout.write(question);
    const next = await lines.next();
    if (!process.stdin.isTTY) process.stdout.write('\n');
    return next.done ? '' : next.value;
  };
  try {
    process.exitCode = await runSetup({ env: process.env, argv: process.argv.slice(2), ask, out: (line) => console.log(line), err: (line) => console.error(line) });
  } finally {
    rl.close();
  }
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) await main();
