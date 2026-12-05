// Configuration of the FlowShip cloud service, from the environment only.
// Secrets never come from files in the repository, and never reach a log.
// The service starts with nothing set and explains what is missing.

import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));

/** Where the database is when DATABASE_PATH is not set (the image sets /data/cloud.sqlite). */
export const DEFAULT_DATABASE_PATH = join(here, '..', 'data', 'cloud.sqlite');

/** The Stripe API version every request pins (docs.stripe.com/api/versioning, read 2026-12-04). */
export const STRIPE_API_VERSION = '2026-11-18.endive';

/** Keys that move real money. The service takes one only in live mode, with every condition of liveModeMissing met. */
export function isLiveStripeKey(key) {
  return typeof key === 'string' && /^(sk|rk)_live_/.test(key.trim());
}

/** Test-mode secret keys (sk_test_, rk_test_). */
export function isTestStripeKey(key) {
  return typeof key === 'string' && /^(sk|rk)_test_[A-Za-z0-9_]+$/.test(key.trim());
}

/** Stripe's own API address. In live mode the key goes only there: STRIPE_API_BASE is refused (tests hand the service a stand-in as a parameter of createService, never as a setting). */
export const STRIPE_API = 'https://api.stripe.com';

/** A host name or address without brackets, in lower case. */
const bare = (host) =>
  String(host ?? '')
    .trim()
    .toLowerCase()
    .replace(/^\[|\]$/g, '')
    .replace(/\.$/, '');

/** True for a name or address on this computer: localhost, *.localhost, 127.0.0.0/8 and ::1. */
export function isLoopbackHost(host) {
  const h = bare(host);
  return h === 'localhost' || h.endsWith('.localhost') || /^127\.\d+\.\d+\.\d+$/.test(h) || h === '::1' || h === '0:0:0:0:0:0:0:1' || /^::ffff:127\./.test(h);
}

/**
 * True for an address or a name that only a private network reaches: private,
 * link-local, shared and unspecified IPv4 and IPv6 ranges, a `.local` or
 * `.test` name, and a name with no dot.
 */
export function isPrivateHost(host) {
  const h = bare(host).replace(/^::ffff:/, '');
  const v4 = /^(\d+)\.(\d+)\.(\d+)\.(\d+)$/.exec(h);
  if (v4) {
    const [a, b] = [Number(v4[1]), Number(v4[2])];
    return a === 0 || a === 10 || a === 127 || (a === 100 && b >= 64 && b <= 127) || (a === 169 && b === 254) || (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168);
  }
  if (h.includes(':')) return h === '::' || /^f[cd]/.test(h) || /^fe[89ab]/.test(h) || isLoopbackHost(h);
  return !h.includes('.') || h.endsWith('.local') || h.endsWith('.test') || isLoopbackHost(h);
}

/** True when `url` is https at an address the internet reaches (what Stripe's webhooks and live redirects need). */
export function isPublicHttpsUrl(url) {
  let u;
  try {
    u = new URL(url);
  } catch {
    return false;
  }
  return u.protocol === 'https:' && !isLoopbackHost(u.hostname) && !isPrivateHost(u.hostname);
}

/** The site's addresses the browser may read the service from: every entry must be public https in live mode. */
const originsOf = (value) => list(value, []);

/** True when `url` is http on this computer (the only place a local webhook secret works). */
function isLocalHttpUrl(url) {
  try {
    const u = new URL(url);
    return u.protocol === 'http:' && isLoopbackHost(u.hostname);
  } catch {
    return false;
  }
}

/**
 * True when STRIPE_API_BASE may take a test key: Stripe's own address exactly (https, no user, port
 * or path), or http or https on this computer (the tests' stand-in). Nothing else ever sees a key.
 */
export function allowedStripeApiBase(value) {
  let u;
  try {
    u = new URL(String(value).trim());
  } catch {
    return false;
  }
  if (u.username || u.password || u.search || u.hash) return false;
  if (u.origin === STRIPE_API && u.pathname === '/') return true;
  return (u.protocol === 'http:' || u.protocol === 'https:') && isLoopbackHost(u.hostname);
}

/** A database that lives only in memory (lost on every restart). Unset means the default file. */
const inMemory = (path) => path === ':memory:' || /^file::memory:/.test(path) || /[?&]mode=memory\b/.test(path);

/** The webhook signing secrets, comma-separated while one is rolled. */
const secretsOf = (value) => list(value, []);

/**
 * What live mode still needs, in the words of the refusal (empty when a live
 * key may run). Live mode is a deliberate choice: the switch, a public https
 * address, Stripe's real signing secret, a long session secret, a database
 * that survives a restart, and the price to sell.
 */
export function liveModeMissing(env = process.env) {
  const missing = [];
  const key = env.STRIPE_SECRET_KEY?.trim() || '';
  if (!/^(sk|rk)_live_[A-Za-z0-9_]+$/.test(key)) missing.push('STRIPE_SECRET_KEY in the form sk_live_ or rk_live_ followed by letters and digits');
  if (env.STRIPE_LIVE?.trim() !== 'yes') missing.push('STRIPE_LIVE=yes');
  if (!isPublicHttpsUrl(env.PUBLIC_URL?.trim() || '')) missing.push('PUBLIC_URL on https at a public address (not loopback, a private address, or a .local or .test name)');
  const secrets = secretsOf(env.STRIPE_WEBHOOK_SECRET);
  if (!secrets.length || !secrets.every((s) => s.startsWith('whsec_') && !s.startsWith('whsec_local_'))) missing.push('STRIPE_WEBHOOK_SECRET from the Stripe webhook endpoint (whsec_, not whsec_local_)');
  if ((env.SESSION_SECRET ?? '').length < 32) missing.push('SESSION_SECRET of at least 32 characters');
  // The remote store, or a database file that survives a restart; never memory.
  if (!remoteStorage(env) && inMemory(env.DATABASE_PATH?.trim() ?? '')) missing.push('the remote store (SUPABASE_URL, SUPABASE_PUBLISHABLE_KEY, FLOWSHIP_DB_TOKEN) or DATABASE_PATH set to a file, not memory');
  if (!env.STRIPE_PRICE_ID?.trim()) missing.push('STRIPE_PRICE_ID');
  // Checkout and the portal send the customer back to SITE_URL; the browser reads the service from ALLOWED_ORIGINS.
  if (!isPublicHttpsUrl(env.SITE_URL?.trim() || '')) missing.push('SITE_URL on https at a public address');
  const origins = originsOf(env.ALLOWED_ORIGINS);
  if (!origins.length || !origins.every(isPublicHttpsUrl)) missing.push("ALLOWED_ORIGINS set to the site's https address, with no localhost entry");
  if (env.STRIPE_API_BASE?.trim()) missing.push(`STRIPE_API_BASE unset (live mode talks only to Stripe, ${STRIPE_API})`);
  // "Manage plan" opens the portal configuration the setup command made (invoices, card update, cancel at period end).
  if (!/^bpc_[A-Za-z0-9_]+$/.test(env.STRIPE_PORTAL_CONFIGURATION?.trim() ?? '')) missing.push('STRIPE_PORTAL_CONFIGURATION from the setup command');
  return missing;
}

/** The tax code the Premium product carries: Software as a service (SaaS), personal use (eligible for Managed Payments). */
export const DEFAULT_PRODUCT_TAX_CODE = 'txcd_10103000';

/** A yes-or-no switch: '' or 'no' is off, 'yes' is on, anything else is a mistake (null). */
const yesNo = (value) => {
  const v = String(value ?? '').trim();
  return v === '' || v === 'no' ? false : v === 'yes' ? true : null;
};

/** The settings that choose the remote store (db-remote.mjs): all three, or none. */
export const REMOTE_STORE_SETTINGS = ['SUPABASE_URL', 'SUPABASE_PUBLISHABLE_KEY', 'FLOWSHIP_DB_TOKEN'];

/** The remote store's settings when all three are set and sound, else null. */
export function remoteStorage(env = process.env) {
  const [url, key, token] = REMOTE_STORE_SETTINGS.map((name) => env[name]?.trim() || '');
  if (!url || !key || !token) return null;
  return { url: url.replace(/\/$/, ''), key, token };
}

/**
 * The one line the service stops with when its storage settings must not run,
 * or '' when they may: one or two of the three remote settings, an address
 * that is not https, or a token shorter than the door takes.
 */
export function storageRefusal(env = process.env) {
  const set = REMOTE_STORE_SETTINGS.filter((name) => env[name]?.trim());
  if (!set.length) return '';
  if (set.length < REMOTE_STORE_SETTINGS.length) {
    const missing = REMOTE_STORE_SETTINGS.filter((name) => !set.includes(name));
    return `Refused to start: the remote store needs SUPABASE_URL, SUPABASE_PUBLISHABLE_KEY and FLOWSHIP_DB_TOKEN together, or none of them. Missing: ${missing.join(', ')}.`;
  }
  let https = false;
  try {
    https = new URL(env.SUPABASE_URL.trim()).protocol === 'https:';
  } catch {
    https = false;
  }
  if (!https) return 'Refused to start: SUPABASE_URL must be an https address.';
  if (env.FLOWSHIP_DB_TOKEN.trim().length < 32) return 'Refused to start: FLOWSHIP_DB_TOKEN is shorter than 32 characters.';
  return '';
}

/**
 * The one line the service stops with when its Stripe settings must not run,
 * or '' when they may. Each line names what is missing or wrong.
 */
export function stripeRefusal(env = process.env) {
  // How tax is handled: Managed Payments (Stripe is the seller and collects it), Stripe Tax (the owner's registrations), or neither.
  for (const name of ['STRIPE_MANAGED_PAYMENTS', 'STRIPE_AUTOMATIC_TAX']) {
    if (yesNo(env[name]) === null) return `Refused to start: ${name} must be yes or no.`;
  }
  if (yesNo(env.STRIPE_MANAGED_PAYMENTS) && yesNo(env.STRIPE_AUTOMATIC_TAX)) {
    return 'Refused to start: STRIPE_MANAGED_PAYMENTS=yes and STRIPE_AUTOMATIC_TAX=yes are both set. With Managed Payments Stripe collects the tax; remove STRIPE_AUTOMATIC_TAX.';
  }
  const key = env.STRIPE_SECRET_KEY?.trim() || '';
  const live = isLiveStripeKey(key);
  if (live) {
    const missing = liveModeMissing(env);
    return missing.length ? `Refused to start with a live Stripe key. Missing: ${missing.join('; ')}.` : '';
  }
  if (env.STRIPE_LIVE?.trim() === 'yes') {
    return 'Refused to start: STRIPE_LIVE=yes is set, but STRIPE_SECRET_KEY is not a live key (sk_live_ or rk_live_). For test mode, remove STRIPE_LIVE.';
  }
  if (env.STRIPE_API_BASE?.trim() && !allowedStripeApiBase(env.STRIPE_API_BASE)) {
    return 'Refused to start: STRIPE_API_BASE may be only Stripe (https://api.stripe.com) or an address on this computer (127.0.0.1, localhost or ::1).';
  }
  const port = num(env.PORT, 8787);
  const host = env.HOST || '127.0.0.1';
  const publicUrl = env.PUBLIC_URL || `http://localhost:${port}`;
  if (secretsOf(env.STRIPE_WEBHOOK_SECRET).some((s) => s.startsWith('whsec_local_')) && !(isLoopbackHost(host) && isLocalHttpUrl(publicUrl))) {
    return 'Refused to start: STRIPE_WEBHOOK_SECRET is a local secret (whsec_local_), which works only when HOST and PUBLIC_URL are on this computer (http on 127.0.0.1, localhost or ::1). Use the signing secret of the Stripe webhook endpoint.';
  }
  return '';
}

const num = (value, fallback) => {
  const n = Number(value);
  return Number.isFinite(n) && value !== undefined && value !== '' ? n : fallback;
};

const list = (value, fallback) =>
  value
    ? String(value)
        .split(',')
        .map((s) => s.trim())
        .filter(Boolean)
    : fallback;

/**
 * Reads the configuration. `env` defaults to process.env; tests pass their own.
 * Throws (one plain line, stripeRefusal) when the Stripe settings must not run:
 * a live key without everything live mode needs, STRIPE_LIVE=yes without a live
 * key, or a local webhook secret off this computer. Everything else missing is
 * reported, not fatal.
 */
export function loadConfig(env = process.env) {
  const stripeKey = env.STRIPE_SECRET_KEY?.trim() || '';
  const refusal = storageRefusal(env) || stripeRefusal(env);
  if (refusal) throw new Error(refusal);
  const live = isLiveStripeKey(stripeKey);
  const port = num(env.PORT, 8787);
  const publicUrl = (env.PUBLIC_URL || `http://localhost:${port}`).replace(/\/$/, '');
  const siteUrl = (env.SITE_URL || 'http://localhost:4321').replace(/\/$/, '');
  const config = {
    port,
    host: env.HOST || '127.0.0.1',
    publicUrl,
    siteUrl,
    allowedOrigins: list(env.ALLOWED_ORIGINS, [siteUrl, 'http://localhost:1420']),
    databasePath: env.DATABASE_PATH || DEFAULT_DATABASE_PATH,
    // Vercel: no disk, several short-lived instances; the storage is the remote store.
    vercel: Boolean(env.VERCEL),
    storage: { remote: remoteStorage(env) },
    // How many proxies in front append to X-Forwarded-For (0: none, use the socket address). README, Proxies.
    // On Vercel its edge is the one proxy in front (it sets X-Forwarded-For), unless TRUST_PROXY says otherwise.
    trustProxy: Math.max(0, Math.floor(num(env.TRUST_PROXY, env.VERCEL ? 1 : 0))),
    limits: {
      signInStarts: num(env.LIMIT_SIGN_IN_STARTS, 30), // per address, per 10 minutes
      newAccounts: num(env.LIMIT_NEW_ACCOUNTS, 10), // per address, per hour
      checkoutsPerHour: num(env.LIMIT_CHECKOUTS, 10), // per account
    },
    sessionSecret: env.SESSION_SECRET || '',
    sessionDays: num(env.SESSION_DAYS, 90),
    google: {
      clientId: env.GOOGLE_CLIENT_ID || '',
      clientSecret: env.GOOGLE_CLIENT_SECRET || '',
      authUrl: env.GOOGLE_AUTH_URL || 'https://accounts.google.com/o/oauth2/v2/auth',
      tokenUrl: env.GOOGLE_TOKEN_URL || 'https://oauth2.googleapis.com/token',
      jwksUrl: env.GOOGLE_JWKS_URL || 'https://www.googleapis.com/oauth2/v3/certs',
      issuers: list(env.GOOGLE_ISSUERS, ['https://accounts.google.com', 'accounts.google.com']),
    },
    stripe: {
      // One mode per running service: every Stripe object and event must be of this mode.
      mode: live ? 'live' : 'test',
      secretKey: live || isTestStripeKey(stripeKey) ? stripeKey : '',
      keyProblem: stripeKey && !live && !isTestStripeKey(stripeKey) ? 'STRIPE_SECRET_KEY is not a Stripe secret key (sk_test_ or rk_test_; sk_live_ or rk_live_ in live mode).' : '',
      webhookSecrets: secretsOf(env.STRIPE_WEBHOOK_SECRET),
      priceId: env.STRIPE_PRICE_ID || '',
      // The portal configuration the setup command made; Stripe's default when unset (test mode).
      portalConfiguration: env.STRIPE_PORTAL_CONFIGURATION?.trim() || '',
      // Stripe as the seller of record (sales tax, VAT, GST, fraud, disputes); off until the owner activated it.
      managedPayments: yesNo(env.STRIPE_MANAGED_PAYMENTS) === true,
      // Stripe Tax on the owner's own registrations, when Managed Payments is off.
      automaticTax: yesNo(env.STRIPE_AUTOMATIC_TAX) === true,
      productTaxCode: env.STRIPE_PRODUCT_TAX_CODE?.trim() || DEFAULT_PRODUCT_TAX_CODE,
      apiBase: (env.STRIPE_API_BASE || STRIPE_API).replace(/\/$/, ''),
      version: STRIPE_API_VERSION,
      toleranceSeconds: num(env.STRIPE_WEBHOOK_TOLERANCE, 300),
    },
    // The model providers Premium runs on (providers.mjs): each one whose key is set takes part, and the use
    // is spread between them by money spent. Each provider's fee is in the price snapshot. OpenRouter also
    // takes its older names (UPSTREAM_API_KEY, UPSTREAM_BASE_URL).
    providers: {
      anthropic: {
        baseUrl: (env.ANTHROPIC_BASE_URL || 'https://api.anthropic.com/v1').replace(/\/$/, ''),
        apiKey: env.ANTHROPIC_KEY?.trim() || '',
        // Strongest first, as brand.json's realModels name them.
        models: list(env.ANTHROPIC_MODELS, ['claude-sonnet-5-5', 'claude-haiku-5-5']),
      },
      openai: {
        baseUrl: (env.OPENAI_BASE_URL || 'https://api.openai.com/v1').replace(/\/$/, ''),
        apiKey: env.OPENAI_KEY?.trim() || '',
        models: list(env.OPENAI_MODELS, ['gpt-6.2-sol', 'gpt-6-luna']),
      },
      openrouter: {
        baseUrl: (env.OPENROUTER_BASE_URL || env.UPSTREAM_BASE_URL || 'https://openrouter.ai/api/v1').replace(/\/$/, ''),
        apiKey: env.OPENROUTER_KEY?.trim() || env.UPSTREAM_API_KEY?.trim() || '',
        // Both default models cache prompts (Anthropic, 512-token minimum).
        models: list(env.PREMIUM_MODELS, ['anthropic/claude-sonnet-5.5', 'anthropic/claude-haiku-5.5']),
      },
    },
    premium: {
      maxOutputTokens: num(env.PREMIUM_MAX_OUTPUT_TOKENS, 4096),
      // The reservation's estimate: bytes of request JSON per token, and the output a step usually needs.
      bytesPerToken: num(env.PREMIUM_BYTES_PER_TOKEN, 2.5),
      outputEstimate: num(env.PREMIUM_OUTPUT_ESTIMATE, 1024),
      // The size limits that put a ceiling on one request's overage (docs/pricing.md).
      maxTextBytes: num(env.PREMIUM_MAX_TEXT_BYTES, 200_000),
      strongMaxTextBytes: num(env.PREMIUM_STRONG_MAX_TEXT_BYTES, 64_000),
      maxImages: num(env.PREMIUM_MAX_IMAGES, 6),
      imageTokenBound: num(env.PREMIUM_IMAGE_TOKEN_BOUND, 2500),
      maxBodyBytes: num(env.PREMIUM_MAX_BODY_BYTES, 8 * 1024 * 1024),
      maxInFlight: num(env.PREMIUM_MAX_IN_FLIGHT, 2),
      paceHoldMs: num(env.PREMIUM_PACE_HOLD_MS, 20_000),
    },
    bucket: {
      capacityUsd: num(env.BUCKET_BURST_USD, 1.0),
      refillUsdPerMonth: num(env.BUCKET_REFILL_USD_PER_MONTH, 4),
      monthDays: num(env.BUCKET_MONTH_DAYS, 31),
    },
    pricingSnapshot: env.PRICING_SNAPSHOT || join(here, '..', 'pricing', 'snapshot.json'),
  };
  return config;
}

/** What is missing, per feature, in plain words. Empty when everything is set. */
export function missingSettings(config) {
  const out = [];
  if (config.vercel && !config.storage.remote) out.push({ feature: 'Storage', missing: [...REMOTE_STORE_SETTINGS], why: 'Vercel has no disk: the service keeps its data in the database (services/cloud/sql/001_storage.sql).' });
  if (!config.sessionSecret) out.push({ feature: 'Accounts', missing: ['SESSION_SECRET'], why: 'Sign-in needs a secret to protect sessions and account ids.' });
  const g = [];
  if (!config.google.clientId) g.push('GOOGLE_CLIENT_ID');
  if (!config.google.clientSecret) g.push('GOOGLE_CLIENT_SECRET');
  if (g.length) out.push({ feature: 'Sign in with Google', missing: g, why: 'Create an OAuth client (Web application) in Google Cloud Console.' });
  const s = [];
  if (!config.stripe.secretKey) s.push('STRIPE_SECRET_KEY');
  if (!config.stripe.webhookSecrets.length) s.push('STRIPE_WEBHOOK_SECRET');
  if (!config.stripe.priceId) s.push('STRIPE_PRICE_ID');
  if (s.length || config.stripe.keyProblem) out.push({ feature: `Premium checkout (Stripe ${config.stripe.mode} mode)`, missing: s, why: config.stripe.keyProblem || `Use the ${config.stripe.mode}-mode keys from the Stripe dashboard.` });
  const keys = PROVIDERS.filter((p) => !config.providers[p].apiKey).map((p) => PROVIDER_KEYS[p]);
  if (keys.length === PROVIDERS.length) out.push({ feature: 'Premium model access', missing: keys, why: 'Set at least one provider key; with all three the use is spread between them.' });
  else if (keys.length) out.push({ feature: 'Premium model providers', missing: keys, why: 'Premium runs on the providers that are set; the missing ones carry no requests.' });
  return out;
}

/** The model providers Premium can run on, in the order a tie is broken (direct ones first: no fee). */
export const PROVIDERS = ['anthropic', 'openai', 'openrouter'];
/** The setting that holds each provider's key. */
export const PROVIDER_KEYS = { anthropic: 'ANTHROPIC_KEY', openai: 'OPENAI_KEY', openrouter: 'OPENROUTER_KEY' };
/** The providers whose key is set. */
export const configuredProviders = (config) => PROVIDERS.filter((p) => config.providers[p].apiKey);

export const ready = {
  accounts: (c) => Boolean(c.sessionSecret && c.google.clientId && c.google.clientSecret),
  billing: (c) => Boolean(c.stripe.secretKey && c.stripe.priceId),
  webhooks: (c) => c.stripe.webhookSecrets.length > 0,
  models: (c) => configuredProviders(c).length > 0,
};
