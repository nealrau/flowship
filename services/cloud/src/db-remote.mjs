// The remote store: the same storage interface as sqliteStore (db.mjs), over
// the one door the database opens (services/cloud/sql/001_storage.sql, and
// 003_profiles.sql for the profile ops):
//   POST {SUPABASE_URL}/rest/v1/rpc/flowship_rpc
//   apikey: {SUPABASE_PUBLISHABLE_KEY}   (a public key)
//   x-flowship-token: {FLOWSHIP_DB_TOKEN} (the service's secret)
//   body {"op": "<name>", "args": {...}}  answer: one JSON value
// Plain fetch, no dependency. Each call has a 5 second limit; a read is tried
// once more when the network or the database failed (never a write: insert,
// take, record, reserve, settle, rate_hit, lease). A failure is a
// StorageError that names the op and the status, never the arguments or the
// token; the service answers it with a plain 503.

import { StorageConflict, StorageError } from './store.mjs';

export { StorageConflict, StorageError };

/** How long one storage call may take. */
export const STORAGE_TIMEOUT_MS = 5_000;

const usageArgs = (u = {}) => ({
  day: u.day,
  requests: u.requests ?? 1,
  input_tokens: u.inputTokens ?? 0,
  cached_tokens: u.cachedTokens ?? 0,
  cache_write_tokens: u.cacheWriteTokens ?? 0,
  output_tokens: u.outputTokens ?? 0,
  cost_usd: u.costUsd ?? 0,
  paced: u.paced ?? 0,
  overage_usd: u.overageUsd ?? 0,
  // The provider that served the request (services/cloud/sql/002_providers.sql); absent when none did.
  ...(u.provider ? { provider: u.provider, provider_cost_usd: u.providerCostUsd ?? null } : {}),
});
const usageFromArgs = (a) =>
  a && { day: a.day, requests: a.requests, inputTokens: a.input_tokens, cachedTokens: a.cached_tokens, cacheWriteTokens: a.cache_write_tokens, outputTokens: a.output_tokens, costUsd: a.cost_usd, paced: a.paced, overageUsd: a.overage_usd, ...(a.provider ? { provider: a.provider, providerCostUsd: a.provider_cost_usd ?? undefined } : {}) };
/** A reserve answer: snake_case on the wire, camelCase in the service. */
const reserveOut = (r) => {
  if (!r) return r;
  const { wait_ms: waitMs, too_large: tooLarge, ...rest } = r;
  return { ...rest, ...(waitMs !== undefined ? { waitMs } : {}), ...(tooLarge !== undefined ? { tooLarge } : {}) };
};
const reserveWire = (r) => {
  if (!r) return r;
  const { waitMs, tooLarge, ...rest } = r;
  return { ...rest, ...(waitMs !== undefined ? { wait_ms: waitMs } : {}), ...(tooLarge !== undefined ? { too_large: tooLarge } : {}) };
};
const clean = (o) => o && Object.fromEntries(Object.entries(o).filter(([, v]) => v !== undefined));

/**
 * Every storage method, its op, and how its arguments go on the wire and come
 * back (`toArgs` for the remote store, `fromArgs` for the local stand-in of the
 * door). `read: true` marks the ops that may be tried a second time.
 */
export const OPS = {
  ping: { op: 'ping', read: true, toArgs: () => ({}), fromArgs: () => [] },
  accountBySubject: { op: 'account_by_subject', read: true, toArgs: (subjectHash) => ({ subject_hash: subjectHash }), fromArgs: (a) => [a.subject_hash] },
  accountById: { op: 'account_by_id', read: true, toArgs: (id) => ({ id }), fromArgs: (a) => [a.id] },
  accountByCustomer: { op: 'account_by_customer', read: true, toArgs: (customer) => ({ customer }), fromArgs: (a) => [a.customer] },
  insertAccount: { op: 'insert_account', toArgs: (id, subjectHash, now) => ({ id, subject_hash: subjectHash, now }), fromArgs: (a) => [a.id, a.subject_hash, a.now] },
  setHandle: { op: 'set_handle', toArgs: (id, handle, now) => ({ id, handle, now }), fromArgs: (a) => [a.id, a.handle, a.now] },
  setPicture: { op: 'set_picture', toArgs: (id, pictureUrl, now) => ({ id, picture_url: pictureUrl ?? null, now }), fromArgs: (a) => [a.id, a.picture_url ?? null, a.now] },
  setCustomer: { op: 'set_customer', toArgs: (id, customer, now) => ({ id, customer, now }), fromArgs: (a) => [a.id, a.customer, a.now] },
  setSubscription: {
    op: 'set_subscription',
    toArgs: (id, subscriptionId, status, premium, now, pastDueSince = null) => ({ id, subscription_id: subscriptionId, status, premium: Boolean(premium), now, past_due_since: pastDueSince }),
    fromArgs: (a) => [a.id, a.subscription_id, a.status, a.premium, a.now, a.past_due_since ?? null],
  },
  grantFor: { op: 'grant_for', read: true, toArgs: (accountId) => ({ account_id: accountId }), fromArgs: (a) => [a.account_id] },
  putGrant: { op: 'put_grant', toArgs: (accountId, note, now) => ({ account_id: accountId, note, now }), fromArgs: (a) => [a.account_id, a.note, a.now] },
  removeGrant: { op: 'remove_grant', toArgs: (accountId) => ({ account_id: accountId }), fromArgs: (a) => [a.account_id] },
  allGrants: { op: 'all_grants', read: true, toArgs: () => ({}), fromArgs: () => [] },
  insertSession: {
    op: 'insert_session',
    toArgs: (tokenHash, accountId, kind, now, expiresAt) => ({ token_hash: tokenHash, account_id: accountId, kind, now, expires_at: expiresAt }),
    fromArgs: (a) => [a.token_hash, a.account_id, a.kind, a.now, a.expires_at],
  },
  sessionByHash: { op: 'session_by_hash', read: true, toArgs: (h) => ({ token_hash: h }), fromArgs: (a) => [a.token_hash] },
  sessionState: { op: 'session_state', read: true, toArgs: (h, month) => clean({ token_hash: h, month }), fromArgs: (a) => [a.token_hash, a.month] },
  deleteSession: { op: 'delete_session', toArgs: (h) => ({ token_hash: h }), fromArgs: (a) => [a.token_hash] },
  insertState: {
    op: 'insert_state',
    toArgs: (r) => ({ state_hash: r.stateHash, verifier: r.verifier, nonce: r.nonce, client: r.client, app_port: r.appPort ?? null, app_state: r.appState ?? null, app_challenge: r.appChallenge ?? null, expires_at: r.expiresAt }),
    fromArgs: (a) => [{ stateHash: a.state_hash, verifier: a.verifier, nonce: a.nonce, client: a.client, appPort: a.app_port, appState: a.app_state, appChallenge: a.app_challenge, expiresAt: a.expires_at }],
  },
  takeState: { op: 'take_state', toArgs: (h) => ({ state_hash: h }), fromArgs: (a) => [a.state_hash] },
  insertCode: {
    op: 'insert_code',
    toArgs: (hash, accountId, challenge, expiresAt) => ({ code_hash: hash, account_id: accountId, challenge, expires_at: expiresAt }),
    fromArgs: (a) => [a.code_hash, a.account_id, a.challenge, a.expires_at],
  },
  takeCode: { op: 'take_code', toArgs: (h) => ({ code_hash: h }), fromArgs: (a) => [a.code_hash] },
  recordEvent: { op: 'record_event', toArgs: (id, type, now) => ({ id, type, now }), fromArgs: (a) => [a.id, a.type, a.now] },
  forgetEvent: { op: 'forget_event', toArgs: (id) => ({ id }), fromArgs: (a) => [a.id] },
  reserve: {
    op: 'reserve',
    toArgs: ({ accountId, id, amount, now, capacity, refillPerMs, staleBefore }) => clean({ account_id: accountId, id, amount, now, capacity, refill_per_ms: refillPerMs, stale_before: staleBefore ?? undefined }),
    fromArgs: (a) => [{ accountId: a.account_id, id: a.id, amount: a.amount, now: a.now, capacity: a.capacity, refillPerMs: a.refill_per_ms, staleBefore: a.stale_before }],
    out: reserveOut,
    wire: reserveWire,
  },
  settle: {
    op: 'settle',
    toArgs: ({ accountId, id, actual, now, capacity, refillPerMs, usage }) => clean({ account_id: accountId, id, actual: actual ?? null, now, capacity, refill_per_ms: refillPerMs, usage: usage ? usageArgs(usage) : undefined }),
    fromArgs: (a) => [{ accountId: a.account_id, id: a.id, actual: a.actual ?? null, now: a.now, capacity: a.capacity, refillPerMs: a.refill_per_ms, usage: usageFromArgs(a.usage) }],
  },
  addUsage: {
    op: 'add_usage',
    toArgs: (accountId, day, counts) => ({ account_id: accountId, ...usageArgs({ ...counts, day }) }),
    fromArgs: (a) => [a.account_id, a.day, usageFromArgs(a)],
  },
  usageFor: { op: 'usage_for', read: true, toArgs: (accountId) => ({ account_id: accountId }), fromArgs: (a) => [a.account_id] },
  totals: { op: 'totals', read: true, toArgs: () => ({}), fromArgs: () => [] },
  rateHit: { op: 'rate_hit', toArgs: (key, max, windowMs, now) => ({ key, max, window_ms: windowMs, now }), fromArgs: (a) => [a.key, a.max, a.window_ms, a.now] },
  leaseTake: { op: 'lease_take', toArgs: (key, holder, ttlMs, now) => ({ key, holder, ttl_ms: ttlMs, now }), fromArgs: (a) => [a.key, a.holder, a.ttl_ms, a.now] },
  leaseRelease: { op: 'lease_release', toArgs: (key, holder) => ({ key, holder }), fromArgs: (a) => [a.key, a.holder] },
  purge: { op: 'purge', toArgs: (now) => ({ now }), fromArgs: (a) => [a.now] },
  // The live test only: its token's role is "test" for the run.
  purgeTest: { op: 'purge_test', toArgs: (prefix) => ({ prefix }), fromArgs: (a) => [a.prefix] },
};

/** The three settings that choose the remote store: all three, or none. */
export const REMOTE_SETTINGS = ['SUPABASE_URL', 'SUPABASE_PUBLISHABLE_KEY', 'FLOWSHIP_DB_TOKEN'];

/**
 * The remote store. `url` is SUPABASE_URL, `key` the publishable key, `token`
 * the service's secret. A failed call throws a StorageError (the op and the
 * status, never the arguments or the token); the caller logs it once.
 */
export function remoteStore({ url, key, token, fetch: fetchImpl = fetch, timeoutMs = STORAGE_TIMEOUT_MS }) {
  const endpoint = `${String(url).replace(/\/$/, '')}/rest/v1/rpc/flowship_rpc`;
  const call = async (op, args, read) => {
    for (let attempt = 1; ; attempt++) {
      const retry = read && attempt === 1;
      let res;
      try {
        res = await fetchImpl(endpoint, {
          method: 'POST',
          headers: { apikey: key, 'x-flowship-token': token, 'content-type': 'application/json', accept: 'application/json' },
          body: JSON.stringify({ op, args }),
          signal: AbortSignal.timeout(timeoutMs),
        });
      } catch {
        if (retry) continue;
        throw new StorageError(op, 0);
      }
      const text = await res.text().catch(() => '');
      if (res.ok) return text ? JSON.parse(text) : null;
      let code;
      try {
        code = JSON.parse(text)?.code;
      } catch {
        code = undefined;
      }
      if (res.status === 409 && code === '23505') throw new StorageConflict(op);
      if (retry && res.status >= 500) continue;
      throw new StorageError(op, res.status, code);
    }
  };
  const store = { kind: 'remote', close: async () => {} };
  for (const [method, spec] of Object.entries(OPS)) {
    store[method] = async (...params) => {
      const answer = await call(spec.op, spec.toArgs(...params), Boolean(spec.read));
      return spec.out ? spec.out(answer) : answer;
    };
  }
  return store;
}
