// The FlowShip cloud service: accounts (Google sign-in), Premium through
// Stripe (one mode per running service: test, or live when config.mjs allows
// it), and the OpenAI-compatible endpoint Premium uses.
// Plain Node: node:http, node:crypto and fetch; its storage is the store it is
// given (store.mjs: the SQLite file, or the database's door on Vercel).
//
// Privacy: the service keeps counts only. It never stores or logs prompts,
// replies, names or email addresses; the Google account id is kept as a keyed
// hash. Request logs hold the method, the path without its query, the status
// and the time taken.

import { createHash, createHmac, randomBytes, randomUUID, timingSafeEqual } from 'node:crypto';
import { setTimeout as delay } from 'node:timers/promises';
import { ready as isReady, missingSettings, isLoopbackHost, configuredProviders, PROVIDER_KEYS, PROVIDERS } from './config.mjs';
import { PLAN, paidPlanActive } from './plan.mjs';
import { AuthError, authorizationUrl, challengeOf, exchangeCode, jwksCache, randomToken, verifyIdToken } from './google.mjs';
import { PREMIUM_STATUSES, StripeError, checkoutParams, stripeClient, verifyWebhook } from './stripe.mjs';
import { bucketRules, levelAt } from './bucket.mjs';
import { StorageConflict, StorageError } from './store.mjs';
import { MeterError, cachesPrompts, costOf, measure, readUsage, reservationFor } from './meter.mjs';
import { MISMATCH_LINE, premiumMismatch, premiumNames, upstreamStop } from './models.mjs';
import { ADAPTERS, COOLDOWN_MS, feeOf, providerOrder } from './providers.mjs';
import { USERNAME_SENTENCES, candidates, fetchPhoto, keptPicture, normalUsername, refusedUsername, suggestionFrom } from './profile.mjs';

const hex = (text) => createHash('sha256').update(text).digest('hex');
const sameText = (a, b) => {
  const x = Buffer.from(String(a ?? ''));
  const y = Buffer.from(String(b ?? ''));
  return x.length === y.length && timingSafeEqual(x, y);
};

class HttpError extends Error {
  constructor(status, code, message) {
    super(message);
    this.status = status;
    this.code = code;
  }
}

/** Cookies by name. A value that is not valid percent-encoding is skipped, never thrown. */
function parseCookies(header) {
  const out = {};
  for (const part of String(header ?? '').split(';')) {
    const at = part.indexOf('=');
    if (at <= 0) continue;
    try {
      out[part.slice(0, at).trim()] = decodeURIComponent(part.slice(at + 1).trim());
    } catch {
      /* a malformed cookie is ignored */
    }
  }
  return out;
}

async function readBody(req, limit) {
  const chunks = [];
  let size = 0;
  for await (const chunk of req) {
    size += chunk.length;
    if (size > limit) throw new HttpError(413, 'too_large', 'The request is too large.');
    chunks.push(chunk);
  }
  return Buffer.concat(chunks);
}

/** A JSON object from the body, or a 400. Never throws anything else. */
async function readJson(req, limit) {
  const raw = await readBody(req, limit);
  let value;
  try {
    value = JSON.parse(raw.toString('utf8') || '{}');
  } catch {
    throw new HttpError(400, 'bad_request', 'The request is not valid JSON.');
  }
  if (!value || typeof value !== 'object' || Array.isArray(value)) throw new HttpError(400, 'bad_request', 'The request must be a JSON object.');
  return value;
}

/**
 * The fields of a chat request that are forwarded, in the caller's order.
 * Everything else is dropped: fields that pick other models or providers
 * (models, route, provider), ask for several answers (n), add paid extras
 * (plugins, web_search_options, service_tier, modalities, audio, prediction,
 * reasoning budgets) or carry personal data (user). The output cap is set by
 * the service. These fields keep prompt caching intact: messages, tools,
 * tool_choice and cache_control pass byte for byte.
 */
export const FORWARDED_FIELDS = new Set([
  'messages',
  'tools',
  'tool_choice',
  'parallel_tool_calls',
  'cache_control',
  'response_format',
  'stop',
  'temperature',
  'top_p',
  'top_k',
  'seed',
  'frequency_penalty',
  'presence_penalty',
  'repetition_penalty',
  'stream',
]);

/**
 * The request as it will be forwarded (the model is filled in later), and
 * its output cap: the smallest cap the caller asked for, never above the
 * service's, sent as max_tokens.
 */
export function prepareForward(body, premium) {
  const asked = [body.max_tokens, body.max_completion_tokens].map(Number).filter((n) => Number.isInteger(n) && n > 0);
  const maxTokens = Math.min(premium.maxOutputTokens, ...asked);
  const forward = { model: '' };
  for (const [k, v] of Object.entries(body)) if (FORWARDED_FIELDS.has(k)) forward[k] = v;
  if ('stream' in forward && typeof forward.stream !== 'boolean') delete forward.stream;
  forward.max_tokens = maxTokens;
  if (forward.stream) forward.stream_options = { include_usage: true };
  return { forward, maxTokens };
}

/** Provider answers that mean the request was refused before any model ran (not billed). */
export const FREE_REFUSALS = new Set([400, 401, 402, 403, 429]);

/**
 * Tools must be the caller's own functions. Server-side tools (web search,
 * code execution and the like) are billed per use by the provider and add
 * input past the reservation, so they are refused.
 */
export function checkTools(tools) {
  if (tools === undefined) return;
  if (!Array.isArray(tools)) throw new HttpError(400, 'bad_request', 'tools must be a list.');
  for (const t of tools) {
    if (!t || typeof t !== 'object' || t.type !== 'function') throw new HttpError(400, 'unsupported', 'Premium takes your own function tools only. Server-side tools need your own key.');
  }
}

/**
 * The routes a browser calls with fetch from the site (apps/site/src/sections/pricing.tsx):
 * they answer an allowed Origin with CORS headers, and its preflight. Every
 * other route (Stripe's webhook, the app's endpoints, the sign-in pages a
 * browser opens as pages) gets none.
 */
export const BROWSER_ROUTES = new Set(['GET /health', 'GET /account', 'GET /account/photo', 'POST /billing/checkout', 'POST /billing/portal', 'POST /auth/logout']);

// The two model ids Premium offers (GET /v1/models) come from brand.json (models.mjs, L42): Flagship's id
// (flow-flagship) asks for the strong tier (plans and hard moments) and is served by it when the allowance can
// pay for it now, else by the fast tier; Clipper's id (flow-clipper), and any other id, by the fast tier. The
// service never serves a stronger tier than the one asked for, and says which tier served in the header
// `x-flowship-tier` (strong or fast).

/** The longest the function may run (vercel.json, maxDuration 300 seconds). */
export const FUNCTION_LIMIT_MS = 300_000;
/**
 * The provider call's own time limit: a minute under the function's, which leaves room for the pacing wait
 * (20 seconds) and three storage calls (5 seconds each), so the charge is always made before Vercel stops.
 */
export const REQUEST_LIMIT_MS = FUNCTION_LIMIT_MS - 60_000;
/**
 * A reservation older than this belongs to a request no instance is running
 * any more (a stopped or frozen instance): the remote store charges it in full
 * at that account's next reserve. Longer than the function and the provider call may run.
 */
export const STALE_RESERVATION_MS = 20 * 60_000;
/** How often an instance forgets what has run out (after a response, never blocking one). */
export const PURGE_EVERY_MS = 10 * 60_000;
/**
 * The rate limit key's secret when SESSION_SECRET is empty (a service that cannot sign anyone in): random,
 * made once per process, so a stored key can never be reversed with a known constant.
 */
const PROCESS_RATE_KEY = randomBytes(32);
/** How often /account may re-read the plan of an account without Premium from Stripe. */
export const REREAD_EVERY_MS = 60_000;
/** How often a paid plan is read from Stripe again when its account asks for models (a lost cancellation). */
export const RECHECK_EVERY_MS = 3_600_000;
/**
 * Managed Payments, no customer yet: a session expires 40 minutes after it is made (Stripe allows 30
 * minutes to 24 hours), so the search for one still open looks 45 minutes back; a completed purchase
 * is looked for over 3 days, as long as Stripe retries an event; at most 10 pages of 100 sessions.
 */
export const OPEN_SESSION_MS = 40 * 60_000;
export const OPEN_SESSION_WINDOW_MS = 45 * 60_000;
export const COMPLETED_SESSION_WINDOW_MS = 3 * 86_400_000;
const SESSION_PAGES = 10;
/** The id of a Stripe reference, given as the id or as the object. */
const idOf = (x) => (typeof x === 'string' ? x : (x?.id ?? null));
/** How long one purchase start may hold its account's billing lease. */
const BILLING_LEASE_MS = 60_000;

/** How long a failed renewal may stay unpaid before Premium ends (plan.mjs). */
export const PAST_DUE_GRACE_MS = PLAN.pastDueGraceDays * 86_400_000;

/**
 * True when a request comes from this computer itself: a loopback socket and no
 * proxy header (a proxy on the same machine forwards everyone from loopback).
 */
export function isLocalRequest(req) {
  const forwarded = ['x-forwarded-for', 'forwarded', 'x-real-ip'].some((h) => req.headers?.[h] !== undefined);
  return !forwarded && isLoopbackHost(String(req.socket?.remoteAddress ?? '').replace(/^::ffff:/, ''));
}

/**
 * Builds the service. `store` is its storage (store.mjs: the SQLite file or the
 * remote store), every method awaited. Everything external is injectable so
 * the tests can run it against local stand-ins: `fetch` (Google, Stripe, the
 * model provider), `now` (the clock), `sleep` (pacing waits) and `stripeApi`,
 * the address of a Stripe stand-in. `stripeApi` is a parameter, never a
 * setting: server.mjs never passes it, so a deployment cannot send a key
 * anywhere but Stripe. `photoFetch` fetches a Google profile photo (a
 * stand-in in the tests); profile.mjs allows only googleusercontent.com.
 */
export function createService({ config, store, snapshot, fetch: fetchImpl = fetch, now = () => Date.now(), sleep = (ms) => delay(ms), log = () => {}, stripeApi, names = premiumNames(log), photoFetch = fetchImpl }) {
  // The names the app shows for Premium (brand.json, L51) must be what this service sends: the
  // same upstream models and host. In live mode a difference stops the service; in test mode it is
  // a warning. Without brand.json only the model routes stop (models.mjs).
  const mismatch = names ? premiumMismatch(config, names) : [];
  if (mismatch.length) {
    if (config.stripe.mode === 'live') throw new Error(MISMATCH_LINE);
    log(`warning: ${MISMATCH_LINE} (${mismatch.join('; ')})`);
  }
  // OpenRouter sends a model to one of several companies unless told which: the route's company, and no other.
  const pins = {};
  for (const p of PROVIDERS) {
    const stop = names && !mismatch.length ? upstreamStop(names, p) : null;
    pins[p] = stop?.provider ? { order: [stop.provider], allow_fallbacks: false } : null;
  }
  /** The providers whose key is set, and until when each one that refused is left out (this instance). */
  const live = configuredProviders(config);
  const coolUntil = new Map();
  const modelsReady = () => isReady.models(config) && names !== null;
  const rules = bucketRules(config.bucket);
  /** The pacing figures every whole step carries. */
  const pacing = () => ({ now: now(), capacity: rules.capacity, refillPerMs: rules.refillPerMs });
  // SQLite: one instance owns the file, so what a stopped instance left running is charged in full now.
  // The remote store has no such step: its reserve charges what is stale (STALE_RESERVATION_MS).
  const ready = (store.recoverAll ? store.recoverAll(pacing()) : Promise.resolve(0)).then((n) => {
    if (n) log(`charged ${n} request(s) that were running when the service stopped`);
  });
  /** A rate limit key as the store keeps it: keyed with the session secret, so no address is ever stored. */
  const rateKey = (key) => createHmac('sha256', config.sessionSecret || PROCESS_RATE_KEY).update(key).digest('hex');
  const limited = async (key, max, windowMs) => {
    if (!(await store.rateHit(rateKey(key), max, windowMs, now()))) throw new HttpError(429, 'rate_limited', 'Too many tries. Wait a few minutes, then try again.');
  };
  let lastPurge = -Infinity;
  /**
   * The caller's address. Behind `trustProxy` proxies, the client's address is
   * the entry the outermost trusted proxy appended to X-Forwarded-For, counted
   * from the end; entries before it were written by the client and are ignored.
   */
  const addressOf = (req) => {
    const hops = config.trustProxy;
    if (hops > 0) {
      const list = String(req.headers['x-forwarded-for'] ?? '')
        .split(',')
        .map((x) => x.trim())
        .filter(Boolean);
      if (list.length >= hops) return list[list.length - hops];
    }
    return req.socket.remoteAddress || 'unknown';
  };
  const billingLocks = new Map(); // account -> promise, so two tabs cannot start two purchases
  const keyFor = jwksCache(config.google.jwksUrl, fetchImpl, now);
  const secure = config.publicUrl.startsWith('https://');
  const redirectUri = `${config.publicUrl}/auth/google/callback`;
  // Two tiers, strongest first, on every provider: Flagship (strong) and Clipper (fast).
  const TIERS = 2;
  for (const p of live) if (config.providers[p].models.length !== TIERS) throw new Error(`The ${p} provider needs two models, strongest first.`);
  if (snapshot) {
    for (const p of live) {
      for (const m of config.providers[p].models) {
        if (!snapshot.models[m]) throw new Error(`The ${p} provider lists ${m}, which has no price in the snapshot.`);
        if (!cachesPrompts(snapshot, m)) log(`note: ${m} has no prompt cache price; prefer a model whose provider caches prompts`);
      }
    }
  }
  const month = () => new Date(now()).toISOString().slice(0, 7);
  const stripeConfig = stripeApi ? { ...config.stripe, apiBase: stripeApi } : config.stripe;
  const stripe = () => stripeClient(stripeConfig, fetchImpl);
  const subjectHash = (sub) => createHmac('sha256', config.sessionSecret).update(`google:${sub}`).digest('hex');
  const cookie = (name, value, maxAge, path = '/') =>
    `${name}=${encodeURIComponent(value)}; Path=${path}; HttpOnly; SameSite=Lax; Max-Age=${maxAge}${secure ? '; Secure' : ''}`;

  /* ------------------------------------------------------------ helpers */

  const send = (res, status, body, headers = {}) => {
    const text = typeof body === 'string' ? body : JSON.stringify(body);
    res.writeHead(status, { 'content-type': typeof body === 'string' ? 'text/plain; charset=utf-8' : 'application/json', 'cache-control': 'no-store', ...headers });
    res.end(text);
  };
  const redirect = (res, location, headers = {}) => {
    res.writeHead(302, { location, 'cache-control': 'no-store', ...headers });
    res.end();
  };

  const corsHeaders = (req) => {
    const origin = req.headers.origin;
    if (!origin || !config.allowedOrigins.includes(origin)) return {};
    return {
      'access-control-allow-origin': origin,
      'access-control-allow-credentials': 'true',
      'access-control-allow-headers': 'content-type, authorization',
      'access-control-allow-methods': 'GET, POST, OPTIONS',
      vary: 'Origin',
    };
  };

  /**
   * The session from a bearer token (the app) or the cookie (the site), in one
   * storage step: the session, its account, its grant and the account's pacing
   * state (the bucket as stored, and what running requests have reserved).
   */
  const sessionOf = async (req, { allowCookie = true } = {}) => {
    const auth = req.headers.authorization ?? '';
    let token = auth.startsWith('Bearer ') ? auth.slice(7).trim() : '';
    let viaCookie = false;
    if (!token && allowCookie) {
      token = parseCookies(req.headers.cookie).fs_session ?? '';
      viaCookie = Boolean(token);
    }
    if (!token) return null;
    const state = await store.sessionState(hex(token), month());
    if (!state?.session || state.session.expires_at < now() || !state.account) return null;
    // The spread: what each provider cost this month, and the provider of the account's last request.
    const spread = { costs: state.providerCosts ?? {}, last: state.provider ?? null };
    return { token, tokenHash: state.session.token_hash, account: state.account, grant: state.grant ?? null, pace: { bucket: state.bucket ?? null, reserved: Number(state.reserved ?? 0), running: Number(state.running ?? 0) }, spread, viaCookie };
  };

  /** A cookie-authenticated change must come from an allowed origin (no cross-site posts). */
  const requireSameSite = (req, session) => {
    if (session?.viaCookie && !config.allowedOrigins.includes(req.headers.origin ?? '')) throw new HttpError(403, 'bad_origin', 'This request must come from the FlowShip site.');
  };

  const newSession = async (accountId, kind) => {
    const token = randomToken(32);
    const expiresAt = now() + config.sessionDays * 86_400_000;
    await store.insertSession(hex(token), accountId, kind, now(), expiresAt);
    return { token, expiresAt };
  };

  /** A paid plan that keeps Premium now: not past due for longer than the grace (plan.mjs, paidPlanActive). */
  const paidPremium = (account) => paidPlanActive(account, now());
  /** Premium now: a grant (the owner's, scripts/grant.mjs), or a paid plan. Revoking a grant ends it at once unless a paid plan is active. */
  const premiumOf = (account, grant) => Boolean(grant) || paidPremium(account);
  const planOf = (account, grant) => (premiumOf(account, grant) ? 'premium' : 'free');

  /* ------------------------------------------------------------ sign-in */

  const signInStart = async (req, res, url) => {
    if (!isReady.accounts(config)) return send(res, 503, `Sign-in is not set up yet. Missing: ${missingSettings(config).flatMap((m) => m.missing).join(', ')}.`);
    await limited(`start:${addressOf(req)}`, config.limits.signInStarts, 10 * 60_000);
    const client = url.searchParams.get('client') === 'app' ? 'app' : 'site';
    let appPort = null;
    let appState = null;
    let appChallenge = null;
    if (client === 'app') {
      appPort = Number(url.searchParams.get('port'));
      appState = url.searchParams.get('state') ?? '';
      appChallenge = url.searchParams.get('challenge') ?? '';
      if (!Number.isInteger(appPort) || appPort < 1024 || appPort > 65535) throw new HttpError(400, 'bad_request', 'The app sent a bad port.');
      if (!/^[A-Za-z0-9_-]{16,128}$/.test(appState)) throw new HttpError(400, 'bad_request', 'The app sent a bad state.');
      if (!/^[A-Za-z0-9_-]{43}$/.test(appChallenge)) throw new HttpError(400, 'bad_request', 'The app sent a bad challenge.');
    }
    const state = randomToken(24);
    const verifier = randomToken(48);
    const nonce = randomToken(16);
    await store.insertState({ stateHash: hex(state), verifier, nonce, client, appPort, appState, appChallenge, expiresAt: now() + 10 * 60_000 });
    redirect(res, authorizationUrl(config.google, { redirectUri, state, challenge: challengeOf(verifier), nonce }), {
      'set-cookie': cookie('fs_oauth', state, 600, '/auth/google/'),
    });
  };

  const signInCallback = async (req, res, url) => {
    const state = url.searchParams.get('state') ?? '';
    const code = url.searchParams.get('code') ?? '';
    const clearState = cookie('fs_oauth', '', 0, '/auth/google/');
    const row = state ? await store.takeState(hex(state)) : null; // single use, even when it fails below
    const fail = (reason) => {
      if (row?.client === 'app') return redirect(res, `http://127.0.0.1:${row.app_port}/callback?error=${encodeURIComponent(reason)}&state=${encodeURIComponent(row.app_state)}`, { 'set-cookie': clearState });
      return redirect(res, `${config.siteUrl}/?signin=failed#pricing`, { 'set-cookie': clearState });
    };
    if (!row || row.expires_at < now()) return fail('expired');
    // The browser that started this sign-in must be the one finishing it.
    if (!sameText(parseCookies(req.headers.cookie).fs_oauth, state)) return fail('state');
    if (url.searchParams.get('error') || !code) return fail('cancelled');
    let claims;
    try {
      const tokens = await exchangeCode(config.google, { code, verifier: row.verifier, redirectUri }, fetchImpl);
      claims = await verifyIdToken(tokens.id_token, { clientId: config.google.clientId, issuers: config.google.issuers, keyFor, nonce: row.nonce, now: now() });
    } catch (error) {
      log(`sign-in refused: ${error instanceof AuthError ? error.message : 'error'}`);
      return fail('token');
    }
    const subject = subjectHash(claims.sub);
    let account = await store.accountBySubject(subject);
    if (!account) {
      if (!(await store.rateHit(rateKey(`new-account:${addressOf(req)}`), config.limits.newAccounts, 3_600_000, now()))) return fail('busy');
      try {
        await store.insertAccount(`acct_${randomUUID().replaceAll('-', '')}`, subject, now());
      } catch (error) {
        // The same person signing in twice at once: the other sign-in made the account.
        if (!(error instanceof StorageConflict)) throw error;
      }
      account = await store.accountBySubject(subject);
    }
    await keepProfile(account, claims);
    if (row.client === 'app') {
      const appCode = randomToken(32);
      await store.insertCode(hex(appCode), account.id, row.app_challenge, now() + 2 * 60_000);
      return redirect(res, `http://127.0.0.1:${row.app_port}/callback?code=${encodeURIComponent(appCode)}&state=${encodeURIComponent(row.app_state)}`, { 'set-cookie': clearState });
    }
    const session = await newSession(account.id, 'web');
    res.writeHead(302, {
      location: `${config.siteUrl}/?signin=ok#pricing`,
      'cache-control': 'no-store',
      'set-cookie': [clearState, cookie('fs_session', session.token, config.sessionDays * 86_400)],
    });
    res.end();
  };

  /**
   * The profile from the verified ID token, at each sign-in: the picture's address as Google has it now (only an
   * https address on googleusercontent.com; anything else, or none, leaves none), and a first username when the
   * account has none, suggested from the Google name (which is then forgotten). Best effort: a failure here is
   * logged and never stops the sign-in.
   */
  const keepProfile = async (account, claims) => {
    try {
      const picture = keptPicture(claims.picture);
      if ((account.picture_url ?? null) !== picture) await store.setPicture(account.id, picture, now());
      if (account.handle) return;
      const tries = [...candidates(suggestionFrom(claims.name)), ...[0, 1, 2].map(() => `user${randomBytes(4).readUInt32BE() % 1_000_000_000}`)];
      for (const name of tries) {
        try {
          await store.setHandle(account.id, name, now());
          return;
        } catch (error) {
          if (!(error instanceof StorageConflict)) throw error;
        }
      }
      log('sign-in: no free username was found; the account has none for now');
    } catch (error) {
      log(`sign-in: the profile was not saved (${error instanceof StorageError ? `storage ${error.op} ${error.status || 'no answer'}` : 'error'})`);
    }
  };

  /** Changes the username: checked (profile.mjs), unique without regard to case, a few times an hour at most. */
  const changeUsername = async (req, res) => {
    const session = await sessionOf(req);
    if (!session) throw new HttpError(401, 'sign_in_required', 'Sign in first.');
    requireSameSite(req, session);
    await limited(`username:${session.account.id}`, config.limits.checkoutsPerHour, 3_600_000);
    const body = await readJson(req, 1024);
    const name = normalUsername(body.username);
    if (!name) throw new HttpError(400, 'bad_username', USERNAME_SENTENCES.shape);
    if (refusedUsername(name)) throw new HttpError(400, 'reserved_username', USERNAME_SENTENCES.reserved);
    if (name !== session.account.handle) {
      try {
        await store.setHandle(session.account.id, name, now());
      } catch (error) {
        if (error instanceof StorageConflict) throw new HttpError(409, 'username_taken', USERNAME_SENTENCES.taken);
        throw error;
      }
    }
    send(res, 200, { username: name }, corsHeaders(req));
  };

  /**
   * The signed-in account's Google photo: fetched from Google now (profile.mjs, fetchPhoto), passed on, never
   * stored. 204 when there is none or Google did not give it. Private to the browser that asked.
   */
  const accountPhoto = async (req, res) => {
    const session = await sessionOf(req);
    if (!session) throw new HttpError(401, 'sign_in_required', 'Sign in first.');
    await limited(`photo:${session.account.id}`, 60, 3_600_000);
    const photo = session.account.picture_url ? await fetchPhoto(session.account.picture_url, photoFetch) : null;
    if (!photo) {
      res.writeHead(204, { 'cache-control': 'private, no-store', ...corsHeaders(req) });
      return res.end();
    }
    res.writeHead(200, { 'content-type': photo.type, 'content-length': String(photo.bytes.length), 'cache-control': 'private, max-age=300', 'x-content-type-options': 'nosniff', ...corsHeaders(req) });
    res.end(photo.bytes);
  };

  /** The app trades its one-time code and PKCE verifier for a session token. */
  const appExchange = async (req, res) => {
    await limited(`exchange:${addressOf(req)}`, config.limits.signInStarts, 10 * 60_000);
    const body = await readJson(req, 4096);
    const row = typeof body.code === 'string' ? await store.takeCode(hex(body.code)) : null;
    if (!row || row.expires_at < now()) throw new HttpError(400, 'bad_code', 'The sign-in code is not valid. Sign in again.');
    if (typeof body.verifier !== 'string' || !sameText(challengeOf(body.verifier), row.challenge)) throw new HttpError(400, 'bad_code', 'The sign-in code is not valid. Sign in again.');
    const session = await newSession(row.account_id, 'app');
    send(res, 200, { token: session.token, expiresAt: session.expiresAt });
  };

  const logout = async (req, res) => {
    const session = await sessionOf(req);
    requireSameSite(req, session);
    if (session) await store.deleteSession(session.tokenHash);
    send(res, 200, { signedIn: false }, { ...corsHeaders(req), 'set-cookie': cookie('fs_session', '', 0) });
  };

  /**
   * An account with a Stripe customer but no Premium: what Stripe holds now, applied as a webhook
   * would apply it (a completed checkout whose events never arrived, a renewal paid meanwhile). At
   * most once per account per minute; a Stripe failure leaves the stored state as it is.
   */
  const rereadPlan = async (account) => {
    if (paidPremium(account) || !isReady.billing(config)) return account;
    // With Managed Payments an account has no customer until its first purchase is attached: its completed
    // sessions are searched instead (a purchase whose events were lost).
    const searchSessions = !account.stripe_customer && Boolean(config.stripe.managedPayments);
    if (!account.stripe_customer && !searchSessions) return account;
    if (!(await store.rateHit(rateKey(`reread:${account.id}`), 1, REREAD_EVERY_MS, now()))) return account;
    try {
      if (searchSessions) await attachCompletedPurchase(stripe(), account);
      else await applyCustomer(account.stripe_customer);
    } catch (error) {
      if (error instanceof StorageError) throw error;
      // A status and Stripe's code, never Stripe's words.
      log(`re-reading the plan from Stripe failed (${error?.stripeStatus ?? error?.code ?? 'error'})`);
      return account;
    }
    return (await store.accountById(account.id)) ?? account;
  };

  const accountInfo = async (req, res) => {
    const session = await sessionOf(req);
    if (!session) return send(res, 200, { signedIn: false, plan: 'free' }, corsHeaders(req));
    const a = await rereadPlan(session.account);
    const grant = Boolean(session.grant);
    const premium = premiumOf(a, grant);
    // What a new request may use now: the level after refilling, less what running requests reserved.
    const available = levelAt(rules, session.pace.bucket, now()) - session.pace.reserved;
    send(
      res,
      200,
      {
        signedIn: true,
        plan: planOf(a, grant),
        status: a.subscription_status ?? null,
        // A grant has nothing to manage in Stripe; a paid plan beside it still does.
        canManage: Boolean(a.stripe_customer) && (!grant || paidPremium(a)),
        // The account number: the owner gives Premium by it (the service keeps no email or name).
        account: a.id,
        // The username the person chose (no @), and whether there is a Google photo to show (GET /account/photo).
        username: a.handle ?? null,
        hasPhoto: Boolean(a.picture_url),
        grant,
        pace: premium ? { level: Math.round(Math.max(0, Math.min(1, available / rules.capacity)) * 100) / 100, pacing: available <= 0 } : null,
      },
      corsHeaders(req),
    );
  };

  /* ------------------------------------------------------------ billing */

  /**
   * Runs `fn` for one account at a time, so two tabs cannot start two purchases:
   * in this instance one after another, and across instances under the
   * account's billing lease in the store (taken around a purchase start, given
   * back after it, and running out by itself should an instance stop).
   */
  const oneAtATime = async (accountId, fn) => {
    while (billingLocks.has(accountId)) await billingLocks.get(accountId).catch(() => {});
    const run = (async () => {
      const key = `billing:${accountId}`;
      const holder = randomUUID();
      const until = now() + 15_000;
      while (!(await store.leaseTake(key, holder, BILLING_LEASE_MS, now()))) {
        if (now() >= until) throw new HttpError(409, 'purchase_busy', 'A purchase is starting in another window. Try again in a moment.');
        await sleep(250);
      }
      try {
        return await fn();
      } finally {
        await store.leaseRelease(key, holder).catch(() => {});
      }
    })();
    billingLocks.set(accountId, run);
    try {
      return await run;
    } finally {
      billingLocks.delete(accountId);
    }
  };

  /**
   * What a customer's existing subscriptions mean for a new checkout. Each
   * state gets a true message and a way forward:
   * - active, trialing, past_due: Premium is on (past_due while Stripe retries).
   * - unpaid: the plan still exists but its payment failed for good. Fix the
   *   card in Manage plan, which turns Premium back on; a second plan would bill twice.
   * - paused: resume it in Manage plan.
   * - incomplete: the first payment never finished, nothing was paid. It is
   *   ended here, and a fresh checkout opens.
   * - canceled, incomplete_expired: nothing open; a fresh checkout opens.
   */
  const settleOldSubscriptions = async (s, customer) => {
    const subs = (await s.listSubscriptions(customer)).data ?? [];
    if (subs.some((x) => ['active', 'trialing'].includes(x.status))) throw new HttpError(409, 'already_premium', 'Premium is already active. Use Manage plan.');
    // A renewal past due beyond the grace (Premium is off) or unpaid: the plan still exists, so fix the card, never buy twice.
    if (subs.some((x) => x.status === 'unpaid' || x.status === 'past_due')) throw new HttpError(409, 'payment_needed', PAYMENT_NEEDED_MESSAGE);
    if (subs.some((x) => x.status === 'paused')) throw new HttpError(409, 'paused', 'Your Premium plan is paused. Resume it in Manage plan.');
    const incomplete = subs.filter((y) => y.status === 'incomplete');
    if (!incomplete.length) return;
    // A payment still in progress (a bank debit can take days), or one waiting for the
    // card holder to confirm it with their bank (3D Secure), is never cancelled:
    // cancelling could charge the user and leave them with no plan. Stripe ends an
    // unconfirmed one by itself (incomplete_expired) after about a day.
    const waiting = await paymentWaiting(s, customer);
    if (waiting === 'processing') throw new HttpError(409, 'payment_processing', PROCESSING_MESSAGE);
    if (waiting === 'confirming') throw new HttpError(409, 'payment_confirming', CONFIRMING_MESSAGE);
    for (const x of incomplete) await s.cancelSubscription(x.id);
  };

  /**
   * No new purchase while a renewal is unpaid (open, or marked uncollectible), even after the plan
   * ended: otherwise buying again after each failed renewal would give the grace days on top of every
   * month paid. An unpaid first invoice gave no Premium, so it never blocks.
   */
  const refuseWhileUnpaid = async (s, customer) => {
    for (const status of ['open', 'uncollectible']) {
      const invoices = (await s.listInvoices(customer, status)).data ?? [];
      if (invoices.some((x) => x.billing_reason !== 'subscription_create')) throw new HttpError(409, 'invoice_unpaid', INVOICE_UNPAID_MESSAGE);
    }
  };

  /** The account's Stripe customer, or null when it has none or it was deleted in Stripe (then it is forgotten). */
  const liveCustomer = async (s, account) => {
    if (!account.stripe_customer) return null;
    let gone = false;
    try {
      gone = (await s.getCustomer(account.stripe_customer)).deleted === true;
    } catch (error) {
      if (error?.stripeStatus !== 404) throw error;
      gone = true;
    }
    if (!gone) return account.stripe_customer;
    log('a Stripe customer was deleted; the account no longer names it');
    await store.setCustomer(account.id, null, now());
    return null;
  };

  /** The account's Stripe customer, made (again, when it was deleted in Stripe) when it has none. */
  const customerFor = async (s, account) => {
    const existing = await liveCustomer(s, account);
    if (existing) return existing;
    // No email or name goes to Stripe from here; Checkout asks for what it needs.
    const key = account.stripe_customer ? `customer-${account.id}-${randomToken(6)}` : `customer-${account.id}`;
    const customer = await s.createCustomer({ metadata: { account: account.id } }, { idempotencyKey: key });
    await store.setCustomer(account.id, customer.id, now());
    return customer.id;
  };

  const checkout = async (req, res) => {
    const session = await sessionOf(req);
    if (!session) throw new HttpError(401, 'sign_in_required', 'Sign in with Google to get Premium.');
    requireSameSite(req, session);
    // Nobody may pay for what cannot be served: billing and the model provider (and sign-in, Stripe's events) all set.
    if (!premiumReady()) throw new HttpError(503, 'premium_not_ready', 'Premium cannot be bought yet: the service is not fully set up. Try again later.');
    await limited(`checkout:${session.account.id}`, config.limits.checkoutsPerHour, 3_600_000);
    const url = await oneAtATime(session.account.id, () => startCheckout(session.account.id));
    send(res, 200, { url }, corsHeaders(req));
  };

  /** This account's checkout sessions in one state made since `sinceMs`, paging through Stripe's list (at most 10 pages of 100). */
  const sessionsOfAccount = async (s, accountId, status, sinceMs) => {
    const found = [];
    let after;
    for (let page = 0; page < SESSION_PAGES; page++) {
      const list = await s.listCheckoutSessionsSince({ status, createdGte: Math.floor(sinceMs / 1000), startingAfter: after });
      const data = list.data ?? [];
      found.push(...data.filter((x) => x.client_reference_id === accountId));
      if (!list.has_more || !data.length) return found;
      after = data.at(-1).id;
    }
    log(`the search for an account's ${status} checkout sessions stopped after ${SESSION_PAGES} pages`);
    return found;
  };

  /**
   * Managed Payments, an account with no customer yet: its newest completed purchase (3 days back), attached
   * and applied as the webhook would. Returns the customer, or null when there is none.
   */
  const attachCompletedPurchase = async (s, account) => {
    const done = (await sessionsOfAccount(s, account.id, 'complete', now() - COMPLETED_SESSION_WINDOW_MS)).find((x) => idOf(x.customer));
    if (!done) return null;
    const customer = idOf(done.customer);
    await store.setCustomer(account.id, customer, now());
    if (idOf(done.subscription)) await applySubscription(idOf(done.subscription), account.id);
    return customer;
  };

  const startCheckout = async (accountId) => {
    let account = await store.accountById(accountId);
    const grant = await store.grantFor(accountId);
    if (grant && !paidPremium(account)) throw new HttpError(409, 'already_premium', 'Premium is already active on this account, given by FlowShip.');
    if (premiumOf(account, grant)) throw new HttpError(409, 'already_premium', 'Premium is already active. Use Manage plan.');
    const s = stripe();
    const hadCustomer = account.stripe_customer;
    // With Managed Payments no customer is made up front: the first purchase makes it, and it is attached then.
    const managed = Boolean(config.stripe.managedPayments);
    let customer = managed ? await liveCustomer(s, account) : await customerFor(s, account);
    let found = false;
    if (managed && !customer) {
      // A purchase of this account that completed but was not applied (its events late or lost): attach it now,
      // as the webhook would, so it is never bought twice.
      customer = await attachCompletedPurchase(s, account);
      found = Boolean(customer);
    }
    account = await store.accountById(account.id);
    if (customer && (customer === hadCustomer || found)) {
      // A plan that still bills (or needs the card fixed, or is paused) means no second purchase;
      // a checkout that is still open is reused, so two tabs make one purchase.
      await settleOldSubscriptions(s, customer);
      await refuseWhileUnpaid(s, customer);
      const open = (await s.listCheckoutSessions(customer)).data ?? [];
      const pending = open.find((x) => x.status === 'open' && typeof x.url === 'string');
      if (pending) return pending.url;
    }
    if (!customer) {
      // Managed Payments, no customer yet: this account's open session, if there is one (two tabs, one purchase).
      const open = (await sessionsOfAccount(s, account.id, 'open', now() - OPEN_SESSION_WINDOW_MS)).find((x) => typeof x.url === 'string');
      if (open) return open.url;
    }
    const params = checkoutParams(config.stripe, {
      account: account.id,
      customer: customer ?? undefined,
      siteUrl: config.siteUrl,
      // Without a customer the session can be found again only by searching recent sessions: it ends in 40 minutes.
      expiresAt: customer ? undefined : Math.floor((now() + OPEN_SESSION_MS) / 1000),
    });
    const checkoutSession = await s.createCheckoutSession(params, { idempotencyKey: `checkout-${account.id}-${randomToken(8)}` });
    return checkoutSession.url;
  };

  /**
   * A purchase completed with another customer than the account's (two checkouts that were open at once,
   * Managed Payments): an account never keeps two paid plans, so the new one is ended now, and the log
   * asks the owner to refund it.
   */
  const endSecondPlan = async (account, subscriptionId) => {
    if (!subscriptionId) return { account: account.id, ignored: 'customer mismatch' };
    const s = stripe();
    const sub = await s.getSubscription(subscriptionId);
    if (!['canceled', 'incomplete_expired'].includes(sub.status)) await s.cancelSubscription(subscriptionId);
    log(`an account bought a second plan with another customer; it was ended: refund the payment of ${subscriptionId} in the Stripe dashboard`);
    return { account: account.id, ignored: 'second plan ended' };
  };

  const portal = async (req, res) => {
    const session = await sessionOf(req);
    if (!session) throw new HttpError(401, 'sign_in_required', 'Sign in first.');
    requireSameSite(req, session);
    if (!isReady.billing(config)) throw new HttpError(503, 'billing_not_configured', 'Premium checkout is not set up yet.');
    if (!session.account.stripe_customer) throw new HttpError(409, 'no_subscription', 'There is no plan to manage yet.');
    await limited(`portal:${session.account.id}`, config.limits.checkoutsPerHour * 2, 3_600_000);
    // The setup command's configuration (invoices, card update, cancel at the end of the period); Stripe's default when unset.
    const p = await stripe().createPortalSession({ customer: session.account.stripe_customer, return_url: `${config.siteUrl}/#pricing`, configuration: config.stripe.portalConfiguration || undefined });
    send(res, 200, { url: p.url }, corsHeaders(req));
  };

  /**
   * Sets Premium from Stripe, the source of truth: the subscription named by
   * the event finds the customer, and then every subscription of that customer
   * decides. Premium is on while any of them is in a Premium state.
   */
  const applySubscription = async (subscriptionId, hintAccountId, { failed = false } = {}) => {
    const s = stripe();
    const sub = await s.getSubscription(subscriptionId);
    const customer = typeof sub.customer === 'string' ? sub.customer : sub.customer?.id;
    const account = (customer && (await store.accountByCustomer(customer))) || (hintAccountId && (await store.accountById(hintAccountId))) || (sub.metadata?.account && (await store.accountById(sub.metadata.account))) || null;
    if (!account) return { ignored: 'unknown account' };
    if (customer && account.stripe_customer && account.stripe_customer !== customer) return { ignored: 'customer mismatch' };
    if (customer && !account.stripe_customer) await store.setCustomer(account.id, customer, now());
    const all = customer ? ((await s.listSubscriptions(customer)).data ?? []) : [sub];
    if (!all.some((x) => x.id === sub.id)) all.push(sub);
    // A paid plan first; a past-due one keeps Premium only within the grace.
    const keeping = all.find((x) => x.status === 'active' || x.status === 'trialing') ?? all.find((x) => PREMIUM_STATUSES.has(x.status));
    let shown = keeping ?? sub;
    let status = shown.status;
    const incomplete = all.filter((x) => x.status === 'incomplete');
    if (!keeping && incomplete.length && customer) {
      const waiting = await paymentWaiting(s, customer);
      if (waiting === 'processing') {
        // Still waiting for the bank: no plan yet, and the screens say the payment is being processed.
        shown = incomplete[0];
        status = 'processing';
      } else if (waiting === 'confirming') {
        // Waiting for the card holder to confirm with their bank (3D Secure). Stripe sends
        // invoice.payment_failed for this too; the subscription is left alone until Stripe
        // says the payment failed for good or the subscription expired.
        shown = incomplete[0];
      } else if (failed) {
        // The payment failed for good: end the unfinished subscription so it can never charge later.
        for (const x of incomplete) await s.cancelSubscription(x.id);
        status = 'canceled';
      }
    }
    // When the renewal failed: the start of the period Stripe could not collect (Stripe's own record,
    // whenever our event arrives), kept while the same subscription stays past due.
    let pastDueSince = null;
    if (status === 'past_due') {
      const periodStart = Number(shown.items?.data?.[0]?.current_period_start ?? shown.current_period_start);
      const known = account.subscription_id === shown.id && account.subscription_status === 'past_due' ? account.past_due_since : null;
      pastDueSince = Math.min(...[known, Number.isFinite(periodStart) && periodStart > 0 ? periodStart * 1000 : null, now()].filter((x) => x != null));
    }
    await store.setSubscription(account.id, shown.id, status, Boolean(keeping), now(), pastDueSince);
    const [updated, grant] = await Promise.all([store.accountById(account.id), store.grantFor(account.id)]);
    return { account: account.id, premium: premiumOf(updated, grant), status };
  };

  /** Applies whatever the customer's subscriptions say now (events that name a customer, not a subscription). */
  const applyCustomer = async (customer, opts) => {
    const subs = customer ? ((await stripe().listSubscriptions(customer)).data ?? []) : [];
    const pick = subs.find((x) => PREMIUM_STATUSES.has(x.status)) ?? subs.find((x) => x.status === 'incomplete') ?? subs[0];
    return pick ? applySubscription(pick.id, null, opts) : { ignored: 'no subscription' };
  };

  /**
   * What the customer's payments are waiting for: 'processing' (a delayed payment
   * method, the bank), 'confirming' (the card holder must confirm with their bank,
   * 3D Secure: requires_action), or '' (nothing: a payment that failed can be ended).
   */
  const paymentWaiting = async (s, customer) => {
    const intents = (await s.listPaymentIntents(customer)).data ?? [];
    if (intents.some((pi) => pi.status === 'processing')) return 'processing';
    if (intents.some((pi) => pi.status === 'requires_action')) return 'confirming';
    return '';
  };
  const INVOICE_UNPAID_MESSAGE = 'An earlier invoice is still unpaid. Pay it, or update your card, in Manage plan first. Then you can get Premium again.';
  const PAYMENT_NEEDED_MESSAGE = 'Your last payment did not go through. Update your card in Manage plan, and Premium turns back on.';
  const PROCESSING_MESSAGE = 'Your payment is being processed. Premium turns on as soon as it clears, which can take a few days.';
  const CONFIRMING_MESSAGE = 'Your bank asked you to confirm the payment. Confirm it where your bank asked. If you do not, it ends by itself within a day, and then you can try again.';

  /**
   * A closed dispute, read back from Stripe: the event body is never trusted for
   * its status or its charge. Only a dispute Stripe reports as lost ends the plan.
   */
  const disputeClosed = async (disputeId) => {
    if (typeof disputeId !== 'string' || !disputeId) return { ignored: 'no dispute' };
    const s = stripe();
    let dispute;
    try {
      dispute = await s.getDispute(disputeId);
    } catch (error) {
      if (error?.stripeStatus === 404) return { ignored: 'unknown dispute' };
      throw error;
    }
    if (dispute.status !== 'lost') return { ignored: 'dispute not lost' };
    return endForLostDispute(s, typeof dispute.charge === 'string' ? dispute.charge : dispute.charge?.id);
  };

  /** Ends every open subscription of the customer behind a disputed charge, and Premium with it. */
  const endForLostDispute = async (s, chargeId) => {
    if (!chargeId) return { ignored: 'no charge' };
    const charge = await s.getCharge(chargeId);
    const customer = typeof charge.customer === 'string' ? charge.customer : charge.customer?.id;
    const account = customer ? await store.accountByCustomer(customer) : null;
    if (!account) return { ignored: 'unknown account' };
    const subs = (await s.listSubscriptions(customer)).data ?? [];
    for (const x of subs) if (!['canceled', 'incomplete_expired'].includes(x.status)) await s.cancelSubscription(x.id);
    await store.setSubscription(account.id, account.subscription_id, 'canceled', false, now());
    return { account: account.id, premium: false };
  };

  const webhook = async (req, res) => {
    const raw = await readBody(req, 1024 * 1024);
    const event = verifyWebhook(raw, req.headers['stripe-signature'], config.stripe.webhookSecrets, { toleranceSeconds: config.stripe.toleranceSeconds, now: now(), mode: config.stripe.mode });
    if (typeof event.id !== 'string' || typeof event.type !== 'string') throw new HttpError(400, 'bad_payload', 'Not a Stripe event.');
    // The effect first, and the event is recorded only after it succeeded. Every effect reads Stripe's current
    // state back (and ending a plan, or a second one, skips what has ended), so running one again, for Stripe's
    // retry or a duplicate, is harmless. A failed effect throws: the answer is a 5xx, nothing is recorded, and
    // Stripe retries. (Recording first lost an event for good when the effect and the forgetting both failed.)
    const result = await applyEvent(event);
    let duplicate = false;
    try {
      duplicate = !(await store.recordEvent(event.id, event.type, now()));
    } catch (error) {
      if (!(error instanceof StorageError)) throw error;
      log(`recording Stripe event ${event.type} failed after its effect (${error.op} ${error.status}); the effect stands`);
    }
    send(res, 200, { received: true, ...(duplicate ? { duplicate: true } : {}), ...result });
  };

  /** What a Stripe event does, read back from Stripe; throws when a step fails (the caller answers 5xx). */
  const applyEvent = async (event) => {
    const obj = event.data?.object ?? {};
    let result = { ignored: 'event type' };
    if (event.type.startsWith('checkout.session.')) {
      // completed, async_payment_succeeded, async_payment_failed (a delayed first payment that failed:
      // the unfinished subscription is ended so it can never charge later).
      const accountId = obj.client_reference_id || obj.metadata?.account;
      const account = accountId ? await store.accountById(accountId) : null;
      const customer = idOf(obj.customer);
      const subscription = idOf(obj.subscription);
      // The session's customer is attached only when the account has none, or it is the same one.
      if (account && customer && account.stripe_customer && account.stripe_customer !== customer) result = await endSecondPlan(account, subscription);
      else {
        if (account && customer && !account.stripe_customer) await store.setCustomer(account.id, customer, now());
        if (account && subscription) result = await applySubscription(subscription, account.id, { failed: event.type === 'checkout.session.async_payment_failed' });
      }
    } else if (event.type.startsWith('customer.subscription.')) {
      result = await applySubscription(obj.id, obj.metadata?.account);
    } else if (event.type === 'invoice.paid' || event.type === 'invoice.payment_failed') {
      const sub = obj.subscription ?? obj.parent?.subscription_details?.subscription;
      if (sub) result = await applySubscription(typeof sub === 'string' ? sub : sub.id, null, { failed: event.type === 'invoice.payment_failed' });
    } else if (event.type === 'payment_intent.processing' || event.type === 'payment_intent.payment_failed' || event.type === 'payment_intent.succeeded') {
      const customer = typeof obj.customer === 'string' ? obj.customer : obj.customer?.id;
      if (customer) result = await applyCustomer(customer, { failed: event.type === 'payment_intent.payment_failed' });
    } else if (event.type === 'charge.dispute.closed') {
      // A lost dispute: the money went back to the card. The plan ends now and does not bill again.
      // The dispute is read back from Stripe; the event body's status and charge are not used.
      result = await disputeClosed(obj.id);
    }
    // A refund changes nothing by itself: Premium follows the subscription, and the owner
    // ends it in the Stripe dashboard if the refund means the plan should stop.
    return result;
  };

  /* ------------------------------------------------------------ Premium models */

  /** The session of a Premium account (one storage step: with its grant and pacing state), or an answer that says why not. */
  const premiumAccount = async (req) => {
    const found = await sessionOf(req, { allowCookie: false });
    if (!found) throw new HttpError(401, 'sign_in_required', 'Sign in to FlowShip to use Premium.');
    const session = await recheckPlan(found);
    if (!premiumOf(session.account, session.grant)) throw new HttpError(402, 'premium_required', 'Premium is not active on this account.');
    return session;
  };

  /**
   * A paid plan whose row was last written over an hour ago is read from Stripe again when the account asks
   * for models: a cancellation whose event was lost ends Premium here (Premium with no payment otherwise).
   * At most once an hour per account (the store's rate limit), also when Stripe fails; a usual request,
   * whose plan was written within the hour, makes no extra call.
   */
  const recheckPlan = async (session) => {
    const a = session.account;
    if (session.grant || !paidPremium(a) || !a.stripe_customer || !isReady.billing(config)) return session;
    if (now() - Number(a.updated_at ?? 0) < RECHECK_EVERY_MS) return session;
    if (!(await store.rateHit(rateKey(`recheck:${a.id}`), 1, RECHECK_EVERY_MS, now()))) return session;
    try {
      await applyCustomer(a.stripe_customer);
    } catch (error) {
      if (error instanceof StorageError) throw error;
      log(`re-reading a paid plan from Stripe failed (${error?.stripeStatus ?? error?.code ?? 'error'})`);
      return session;
    }
    return { ...session, account: (await store.accountById(a.id)) ?? a };
  };

  const listModels = async (req, res) => {
    await premiumAccount(req);
    if (!names) throw new HttpError(503, 'models_not_configured', 'Premium models are not set up yet.');
    send(res, 200, {
      object: 'list',
      data: [
        { id: names.ids.strong, object: 'model', created: 0, owned_by: 'flowship' },
        { id: names.ids.fast, object: 'model', created: 0, owned_by: 'flowship' },
      ],
    });
  };

  /**
   * The answer for a step larger than Premium takes. A stable code the app can
   * act on, and a message it can show as it is: what happened, what to do.
   */
  const tooLarge = () => {
    const kb = Math.round(config.premium.maxTextBytes / 1000);
    return new HttpError(
      413,
      'premium_request_too_large',
      `This step is larger than Premium takes at once (${kb} KB of text and ${config.premium.maxImages} images). Shorten the task, or use your own key for it.`,
    );
  };

  /** Failures that happen before the request reaches the provider (nothing can be billed). */
  const neverSent = (error) => ['ECONNREFUSED', 'ENOTFOUND', 'EAI_AGAIN', 'UND_ERR_CONNECT_TIMEOUT'].includes(error?.cause?.code ?? error?.code);

  /**
   * One model request: three storage steps in the usual case (the session with
   * its pacing state, reserve, and settle with the usage). Waiting, a second
   * try or a pacing answer add steps only when they happen.
   */
  const chat = async (req, res) => {
    const session = await premiumAccount(req);
    const account = session.account;
    if (!modelsReady()) throw new HttpError(503, 'models_not_configured', 'Premium models are not set up yet.');
    let body;
    try {
      body = await readJson(req, config.premium.maxBodyBytes);
    } catch (error) {
      throw error instanceof HttpError && error.status === 413 ? tooLarge() : error;
    }

    // What is forwarded: allowed fields only, in the caller's order (so the
    // cached prefix stays byte for byte), then the model and the output cap the
    // service sets. Every output cap the caller sent is folded into max_tokens,
    // the cap OpenAI-compatible providers honor, never above the reserved cap.
    const { forward, maxTokens } = prepareForward(body, config.premium);
    checkTools(forward.tools);

    let size;
    try {
      size = measure(forward, config.premium);
    } catch (error) {
      if (error instanceof MeterError && error.status === 413) throw tooLarge();
      if (error instanceof MeterError) throw new HttpError(error.status, 'unsupported', error.message);
      throw error;
    }
    const limits = { ...config.premium, maxOutputTokens: maxTokens };
    if (size.textBytes > config.premium.maxTextBytes) throw tooLarge();
    // The strongest model takes requests up to its own, smaller size limit (the overage ceiling, docs/pricing.md).
    // Each tier is reserved at its most expensive model among the providers that are set, so the reservation
    // holds whichever provider serves; the charge is the serving model's real cost.
    const costs = [...Array(TIERS).keys()].map((i) => {
      if (i < TIERS - 1 && size.textBytes > config.premium.strongMaxTextBytes) return Infinity;
      const r = Math.max(...live.map((p) => reservationFor(snapshot, config.providers[p].models[i], size, limits).usd));
      return r > rules.capacity ? Infinity : r;
    });
    if (costs.every((c) => !Number.isFinite(c))) throw tooLarge();

    // Fast first: the tier the request asks for (flow-flagship: strong; anything else: fast). The strong
    // tier serves only when asked for and the allowance can pay for it now; otherwise the fast tier does.
    // Pacing (waiting) happens only when even the fast tier cannot be paid.
    const fast = TIERS - 1;
    const askedStrong = body.model === names.ids.strong && Number.isFinite(costs[0]);
    const tierName = (i) => (i === 0 ? 'strong' : 'fast');
    const deadline = now() + config.premium.paceHoldMs;
    let tier;
    let reservation;
    let reservedAmount = 0;
    let paced = 0;
    // What the session step said, kept up to date by every reserve answer.
    let available = levelAt(rules, session.pace.bucket, now()) - session.pace.reserved;
    let running = session.pace.running;
    /**
     * One reserve step. It always runs, even when the account looks busy: it is the
     * step that charges what a stopped instance left (which counts as running until
     * then). A slot above the account's limit (taken at the same moment by another
     * request, on any instance) is given back at once.
     */
    const reserveTier = async (i) => {
      const id = randomUUID();
      const r = await store.reserve({ accountId: account.id, id, amount: costs[i], ...pacing(), staleBefore: now() - STALE_RESERVATION_MS });
      available = r.level - r.reserved;
      running = r.running;
      if (r.ok && r.running > config.premium.maxInFlight) {
        // Given back by a settle of nothing (no cost, no usage): take_reservation is not the service's op.
        await store.settle({ accountId: account.id, id, actual: 0, ...pacing() });
        running -= 1;
        available += costs[i];
        return { ok: false, waitMs: 250, busy: true };
      }
      return r;
    };
    for (;;) {
      let waitMs = 250;
      let busy = false;
      // The strong tier only when asked for and the allowance can pay for it (as far as the last step saw).
      if (askedStrong && costs[0] <= available) {
        const strong = await reserveTier(0);
        if (strong.ok) {
          tier = 0;
          reservation = strong.id;
          reservedAmount = costs[0];
          break;
        }
        busy = Boolean(strong.busy);
      }
      if (!busy) {
        const r = await reserveTier(fast);
        if (r.ok) {
          tier = fast;
          reservation = r.id;
          reservedAmount = costs[fast];
          break;
        }
        waitMs = r.waitMs;
      }
      paced = 1;
      const left = deadline - now();
      if (waitMs > left) {
        await store.addUsage(account.id, new Date(now()).toISOString().slice(0, 10), { requests: 0, paced: 1 });
        const seconds = Math.max(1, Math.ceil(waitMs / 1000));
        const minutes = Math.ceil(seconds / 60);
        // The tier that would serve it now: strong only when asked for and payable (busy slots, not the allowance, made it wait).
        const would = askedStrong && available >= costs[0] ? 0 : fast;
        res.writeHead(429, { 'content-type': 'application/json', 'retry-after': String(seconds), 'cache-control': 'no-store', 'x-flowship-tier': tierName(would) });
        return res.end(
          JSON.stringify({
            error: {
              type: 'pacing',
              code: 'flow_pacing',
              message: `Flow is pacing itself after heavy use. It continues in about ${minutes} minute${minutes === 1 ? '' : 's'}.`,
              retry_after_seconds: seconds,
            },
          }),
        );
      }
      await sleep(Math.max(1, Math.min(waitMs, left)));
    }

    // Which provider serves: the account's own while its last request was recent (a task keeps one provider
    // and its prompt cache stays warm), else the one that cost least this month. One that refused before any
    // model ran is left out for COOLDOWN_MS (unless every provider is).
    const resting = live.filter((p) => (coolUntil.get(p) ?? 0) > now());
    const fresh = live.filter((p) => !resting.includes(p));
    const order = providerOrder({ available: fresh.length ? fresh : live, costs: session.spread.costs, last: session.spread.last, now: now() });
    let provider = null;
    let model = '';

    // When the client goes away, the provider request is stopped too.
    const abort = new AbortController();
    res.on('close', () => {
      if (!res.writableFinished) abort.abort();
    });
    let sent = false;
    let refused = false;
    let counts = null;
    const day = new Date(now()).toISOString().slice(0, 10);
    let settled = false;
    /**
     * The charge, made before the reply's last byte (Vercel may freeze or end the function once the response is
     * sent, and a charge after it could be lost): the real usage at the serving model's prices when it was read; nothing when the request reached no provider or every provider refused it before running a
     * model (a 4xx, which providers do not bill); otherwise the whole reservation. Once only. When it fails the
     * reply still ends, and the reservation is left for the stale rule.
     */
    const settleNow = async () => {
      if (settled) return;
      settled = true;
      const actual = counts && provider ? costOf(snapshot, model, counts, { oneHourCache: size.oneHourCache }) : !sent || refused ? 0 : null;
      // As the store charges it: the real cost, or the whole reservation when the usage never arrived.
      const cost = actual === null ? reservedAmount : Math.max(0, actual);
      const usage = {
        day,
        requests: 1,
        inputTokens: counts?.prompt ?? 0,
        cachedTokens: counts?.cached ?? 0,
        cacheWriteTokens: counts?.written ?? 0,
        outputTokens: counts?.completion ?? 0,
        costUsd: cost,
        overageUsd: Math.max(0, cost - reservedAmount),
        paced,
        // The provider that served it: its month's cost grows by what it is paid (with its fee), and the
        // account stays on it for a while.
        ...(provider ? { provider, providerCostUsd: cost * (1 + feeOf(snapshot, provider)) } : {}),
      };
      try {
        // Removing the reservation, charging and adding the day's usage: one whole step.
        const result = await store.settle({ accountId: account.id, id: reservation, actual, ...pacing(), usage });
        if (result?.overage > 0) log(`overage: ${result.overage.toFixed(6)} USD above the reservation on ${model}`);
      } catch (error) {
        log(`settling a request failed: ${error instanceof StorageError ? `${error.op} ${error.status}` : (error?.name ?? 'error')}`);
      }
    };
    const signal = AbortSignal.any([abort.signal, AbortSignal.timeout(REQUEST_LIMIT_MS)]);
    try {
      let upstream = null;
      for (const p of order) {
        const pModel = config.providers[p].models[tier];
        const call = ADAPTERS[p].request(forward, { model: pModel, maxTokens, tier, pin: pins[p], apiKey: config.providers[p].apiKey, baseUrl: config.providers[p].baseUrl, accountId: account.id });
        sent = true;
        refused = false;
        let answer;
        try {
          // A generation may take minutes; none may hold the account's slot for ever.
          answer = await fetchImpl(call.url, { method: 'POST', headers: call.headers, body: JSON.stringify(call.body), signal });
        } catch (error) {
          if (!neverSent(error)) throw error;
          // It never reached the provider: nothing ran, nothing is billed; the next provider is tried.
          sent = false;
          log(`provider ${p} could not be reached`);
          coolUntil.set(p, now() + COOLDOWN_MS);
          continue;
        }
        if (!answer.ok && FREE_REFUSALS.has(answer.status)) {
          // Refused before any model ran, and not billed: bad request, no key, no credit, forbidden, rate limited.
          // The provider's own words can name its account or its credit: they stay in our log as a status only.
          await answer.body?.cancel().catch(() => {});
          log(`provider ${p} answered ${answer.status}`);
          refused = true;
          coolUntil.set(p, now() + COOLDOWN_MS);
          continue;
        }
        provider = p;
        model = pModel;
        upstream = answer;
        break;
      }
      if (!upstream) {
        // Every provider refused before any model ran, or none could be reached: nothing is billed.
        await settleNow();
        return send(res, 502, { error: { type: 'upstream', code: 'model_service', message: 'The model service could not answer this request. Try again in a moment.' } });
      }
      const adapter = ADAPTERS[provider];
      const translated = Boolean(adapter.json);
      // The real model that served, by its maker's name, and the company the request went to (next to the tier).
      const headers = {
        'content-type': translated ? (forward.stream ? 'text/event-stream' : 'application/json') : (upstream.headers.get('content-type') ?? 'application/json'),
        'cache-control': 'no-store',
        'x-flowship-tier': tierName(tier),
        'x-flowship-model': names.providers[provider]?.runsOn[tier] ?? model,
        'x-flowship-provider': upstreamStop(names, provider)?.company ?? provider,
        'x-flow-tier': String(tier),
        'x-flow-model': model,
        'x-flow-paced': String(paced),
      };
      if (!upstream.ok) {
        await upstream.body?.cancel().catch(() => {});
        log(`provider ${provider} answered ${upstream.status}`);
        // Anything else (a timeout such as 408 or 499, a 5xx) may have run, so it costs the reservation.
        await settleNow();
        send(res, 502, { error: { type: 'upstream', code: 'model_service', message: 'The model service could not answer this request. Try again in a moment.' } });
      } else if (!forward.stream || !upstream.body) {
        let text = await upstream.text();
        try {
          if (translated) text = adapter.json(text, model);
          counts = readUsage(JSON.parse(text).usage);
        } catch {
          counts = null;
        }
        await settleNow();
        res.writeHead(upstream.status, headers);
        res.end(text);
      } else {
        res.writeHead(upstream.status, headers);
        const translate = translated ? adapter.stream(model) : null;
        let pending = '';
        const decoder = new TextDecoder();
        /** Reads the usage from the chat-format lines as they pass (only counts are read). */
        const scan = (text) => {
          pending += text;
          let nl;
          while ((nl = pending.indexOf('\n')) >= 0) {
            const line = pending.slice(0, nl).trim();
            pending = pending.slice(nl + 1);
            if (line.startsWith('data:') && line.includes('"usage"')) {
              try {
                const found = readUsage(JSON.parse(line.slice(5)).usage);
                if (found) counts = found;
              } catch {
                /* a partial or non-JSON line: not usage */
              }
            }
          }
        };
        for await (const chunk of upstream.body) {
          if (translate) {
            const out = translate(decoder.decode(chunk, { stream: true }));
            if (out) {
              res.write(out);
              scan(out);
            }
          } else {
            res.write(chunk);
            scan(decoder.decode(chunk, { stream: true }));
          }
        }
        // After the last chunk is written and before the stream is ended.
        await settleNow();
        res.end();
      }
    } catch (error) {
      if (neverSent(error)) sent = false;
      log(`provider request ended early: ${error?.name ?? 'error'}`);
      await settleNow();
      if (!res.headersSent && !res.destroyed) send(res, 502, { error: { type: 'upstream', code: 'model_service', message: 'The model service did not answer. Try again.' } });
      else res.end();
    } finally {
      // Whatever path was taken, the request is charged once (here only when an error came before the charge).
      await settleNow();
    }
  };

  /* ------------------------------------------------------------ status */

  /** Premium can be bought now: sign-in, checkout, Stripe's events and the models are all set. */
  const premiumReady = () => isReady.accounts(config) && isReady.billing(config) && isReady.webhooks(config) && modelsReady();

  /** The service's own page: the mode and what is missing for this computer only; anyone else gets the name and ok. */
  const statusPage = (req, res) => {
    if (!isLocalRequest(req)) return send(res, 200, 'FlowShip cloud service\nok\n');
    const missing = missingSettings(config);
    const lines = [`FlowShip cloud service (Stripe ${config.stripe.mode} mode).`, ''];
    if (!missing.length) lines.push('Everything is set.');
    for (const m of missing) lines.push(`${m.feature}: missing ${m.missing.join(', ') || 'a valid value'}. ${m.why}`);
    send(res, 200, `${lines.join('\n')}\n`);
  };

  /* ------------------------------------------------------------ router */

  const routes = {
    'GET /': (req, res) => statusPage(req, res),
    // For the site and for a host's health check. It never calls Stripe, and it says only
    // whether Premium can be bought now; what is missing stays on the service's own page and in its log.
    // It also names the provider keys that are not set (names only, never a value): Premium runs on the others.
    'GET /health': (req, res) => send(res, 200, { ok: true, premium: premiumReady(), providersMissing: PROVIDERS.filter((p) => !live.includes(p)).map((p) => PROVIDER_KEYS[p]) }),
    'GET /auth/google/start': (req, res, url) => signInStart(req, res, url),
    'GET /auth/google/callback': (req, res, url) => signInCallback(req, res, url),
    'POST /auth/app/exchange': (req, res) => appExchange(req, res),
    'POST /auth/logout': (req, res) => logout(req, res),
    'GET /account': (req, res) => accountInfo(req, res),
    'GET /account/photo': (req, res) => accountPhoto(req, res),
    'POST /account/username': (req, res) => changeUsername(req, res),
    'POST /billing/checkout': (req, res) => checkout(req, res),
    'POST /billing/portal': (req, res) => portal(req, res),
    'POST /stripe/webhook': (req, res) => webhook(req, res),
    'GET /v1/models': (req, res) => listModels(req, res),
    'POST /v1/chat/completions': (req, res) => chat(req, res),
  };

  const handler = async (req, res) => {
    const started = now();
    const url = new URL(req.url ?? '/', 'http://localhost');
    // The site's fetch calls: an allowed Origin gets CORS headers on every answer of
    // these routes (errors included), and their preflight is answered.
    const browser = req.method === 'OPTIONS' ? [...BROWSER_ROUTES].some((r) => r.endsWith(` ${url.pathname}`)) : BROWSER_ROUTES.has(`${req.method} ${url.pathname}`);
    if (browser) {
      res.setHeader('vary', 'Origin');
      for (const [k, v] of Object.entries(corsHeaders(req))) res.setHeader(k, v);
    }
    try {
      if (req.method === 'OPTIONS') {
        res.writeHead(204, { 'access-control-max-age': '600' });
        return res.end();
      }
      const route = routes[`${req.method} ${url.pathname}`];
      if (!route) return send(res, 404, { error: { type: 'not_found', message: 'Not found.' } });
      await ready;
      await route(req, res, url);
    } catch (error) {
      if (error instanceof StorageError) {
        // The op and the status only: never the arguments or the token.
        log(`storage ${error.op} failed on ${req.method} ${url.pathname}: ${error.status || 'no answer'}`);
        if (!res.headersSent) send(res, 503, { error: { type: 'storage_unavailable', code: 'storage_unavailable', message: 'The service could not reach its storage. Try again in a moment.' } });
        else res.end();
        return;
      }
      const known = error instanceof HttpError || error instanceof StripeError;
      const status = known ? error.status : 500;
      const code = known ? error.code : 'server_error';
      const message = known ? error.message : 'Something went wrong. Try again.';
      if (!known) log(`error on ${req.method} ${url.pathname}: ${error?.name ?? 'error'}`);
      if (error?.detail) log(`error on ${req.method} ${url.pathname}: ${error.detail}`);
      if (!res.headersSent) send(res, status, { error: { type: code, code, message } });
      else res.end();
    } finally {
      log(`${req.method} ${url.pathname} ${res.statusCode} ${now() - started}ms`);
      // Forget what has run out, at most once per PURGE_EVERY_MS per instance: after the answer, never blocking one.
      if (now() - lastPurge >= PURGE_EVERY_MS) {
        lastPurge = now();
        store.purge(now()).catch((error) => log(`storage purge failed: ${error?.status ?? 'error'}`));
      }
    }
  };

  return { handler, rules, store, config, ready };
}
