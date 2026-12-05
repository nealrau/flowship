// Storage for the cloud service: node:sqlite, one file (or memory in tests).
// It keeps counts only: no prompts, no replies, no names, no email addresses.
// The Google account id is stored as a keyed hash, never as itself.
//
// openDb gives the synchronous tables (the tests and the local scripts look
// into them). sqliteStore wraps them in the one storage interface the service
// uses, whose every method is awaited: the same methods as the remote store
// (db-remote.mjs, services/cloud/sql/001_storage.sql), with the same rows and
// the same pacing math, each whole step (reserve, settle) in one transaction.

import { DatabaseSync } from 'node:sqlite';
import { chmodSync, closeSync, existsSync, mkdirSync, openSync } from 'node:fs';
import { dirname } from 'node:path';
import { levelAt } from './bucket.mjs';
import { StorageConflict } from './store.mjs';

const SCHEMA = `
CREATE TABLE IF NOT EXISTS accounts (
  id TEXT PRIMARY KEY,
  subject_hash TEXT NOT NULL UNIQUE,
  created_at INTEGER NOT NULL,
  stripe_customer TEXT UNIQUE,
  subscription_id TEXT,
  subscription_status TEXT,
  premium INTEGER NOT NULL DEFAULT 0,
  updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS sessions (
  token_hash TEXT PRIMARY KEY,
  account_id TEXT NOT NULL REFERENCES accounts(id),
  kind TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  expires_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS oauth_states (
  state_hash TEXT PRIMARY KEY,
  verifier TEXT NOT NULL,
  nonce TEXT NOT NULL,
  client TEXT NOT NULL,
  app_port INTEGER,
  app_state TEXT,
  app_challenge TEXT,
  expires_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS app_codes (
  code_hash TEXT PRIMARY KEY,
  account_id TEXT NOT NULL,
  challenge TEXT NOT NULL,
  expires_at INTEGER NOT NULL
);
-- Premium given by the owner, without Stripe (scripts/grant.mjs). A note says why; never a name or an email.
CREATE TABLE IF NOT EXISTS grants (
  account_id TEXT PRIMARY KEY REFERENCES accounts(id),
  note TEXT NOT NULL,
  created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS webhook_events (
  id TEXT PRIMARY KEY,
  type TEXT NOT NULL,
  received_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS buckets (
  account_id TEXT PRIMARY KEY,
  level REAL NOT NULL,
  at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS usage (
  account_id TEXT NOT NULL,
  day TEXT NOT NULL,
  requests INTEGER NOT NULL DEFAULT 0,
  input_tokens INTEGER NOT NULL DEFAULT 0,
  cached_tokens INTEGER NOT NULL DEFAULT 0,
  cache_write_tokens INTEGER NOT NULL DEFAULT 0,
  output_tokens INTEGER NOT NULL DEFAULT 0,
  cost_usd REAL NOT NULL DEFAULT 0,
  paced INTEGER NOT NULL DEFAULT 0,
  overage_usd REAL NOT NULL DEFAULT 0,
  PRIMARY KEY (account_id, day)
);
CREATE TABLE IF NOT EXISTS reservations (
  id TEXT PRIMARY KEY,
  account_id TEXT NOT NULL,
  amount REAL NOT NULL,
  created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS reservations_account ON reservations(account_id);
-- What one process kept in memory, now in the store (shared by every instance of the remote store).
CREATE TABLE IF NOT EXISTS rate_windows (
  key TEXT PRIMARY KEY,
  count INTEGER NOT NULL,
  until INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS leases (
  key TEXT PRIMARY KEY,
  holder TEXT NOT NULL,
  until INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS sticky (
  key TEXT PRIMARY KEY,
  tier INTEGER NOT NULL,
  until INTEGER NOT NULL
);
-- What each model provider cost this month, with its fee (the spread goes to the lowest). As 002_providers.sql.
CREATE TABLE IF NOT EXISTS provider_costs (
  month TEXT NOT NULL,
  provider TEXT NOT NULL,
  cost_usd REAL NOT NULL DEFAULT 0,
  PRIMARY KEY (month, provider)
);
-- The provider an account's last request ran on, and when (an account stays on it while it is recent).
CREATE TABLE IF NOT EXISTS account_providers (
  account_id TEXT PRIMARY KEY,
  provider TEXT NOT NULL,
  at INTEGER NOT NULL
);
`;

/** The providers the store records (config.mjs, PROVIDERS); anything else is not recorded. */
const PROVIDER_NAMES = new Set(['anthropic', 'openai', 'openrouter']);
/** How long the store keeps an account's last provider (the service uses the last 10 minutes of it). */
export const ACCOUNT_PROVIDER_KEEP_MS = 86_400_000;

/**
 * Opens (or creates) the database. A new file is readable by this user only
 * (0600), in a folder only this user can enter (0700); SQLite's -wal and -shm
 * files live in the same folder.
 */
export function openDb(path = ':memory:') {
  const files = path === ':memory:' ? [] : [path, `${path}-wal`, `${path}-shm`];
  if (path !== ':memory:') {
    // Everything this process creates from here on (SQLite's -wal and -shm
    // files included) is for this user only. The service process owns the
    // database, so the umask stays tight for its lifetime.
    process.umask(0o077);
    const dir = dirname(path);
    mkdirSync(dir, { recursive: true, mode: 0o700 });
    chmodSync(dir, 0o700); // every start, also for a folder made earlier
    if (!existsSync(path)) closeSync(openSync(path, 'a', 0o600));
    for (const f of files) if (existsSync(f)) chmodSync(f, 0o600);
  }
  const db = new DatabaseSync(path);
  db.exec('PRAGMA journal_mode = WAL;');
  db.exec('PRAGMA busy_timeout = 2000;');
  db.exec(SCHEMA);
  // Databases made before the overage column existed.
  const cols = db.prepare('PRAGMA table_info(usage)').all().map((c) => c.name);
  if (!cols.includes('overage_usd')) db.exec('ALTER TABLE usage ADD COLUMN overage_usd REAL NOT NULL DEFAULT 0');
  // Databases made before the past-due grace existed (plan.mjs, pastDueGraceDays).
  const accountCols = db.prepare('PRAGMA table_info(accounts)').all().map((c) => c.name);
  if (!accountCols.includes('past_due_since')) db.exec('ALTER TABLE accounts ADD COLUMN past_due_since INTEGER');
  // The profile (services/cloud/sql/003_profiles.sql): the username the person chose and the address of their
  // Google picture. The column is "handle" so no column of the account is ever called a name.
  if (!accountCols.includes('handle')) db.exec('ALTER TABLE accounts ADD COLUMN handle TEXT');
  if (!accountCols.includes('picture_url')) db.exec('ALTER TABLE accounts ADD COLUMN picture_url TEXT');
  db.exec('CREATE UNIQUE INDEX IF NOT EXISTS accounts_handle ON accounts(lower(handle))');
  // The first write made the -wal and -shm files: tighten them too.
  for (const f of files) if (existsSync(f)) chmodSync(f, 0o600);
  return wrap(db);
}

function wrap(db) {
  const q = (sql) => db.prepare(sql);
  const s = {
    accountBySubject: q('SELECT * FROM accounts WHERE subject_hash = ?'),
    accountById: q('SELECT * FROM accounts WHERE id = ?'),
    accountByCustomer: q('SELECT * FROM accounts WHERE stripe_customer = ?'),
    insertAccount: q('INSERT INTO accounts (id, subject_hash, created_at, updated_at) VALUES (?, ?, ?, ?)'),
    grantFor: q('SELECT * FROM grants WHERE account_id = ?'),
    putGrant: q('INSERT INTO grants (account_id, note, created_at) VALUES (?, ?, ?) ON CONFLICT(account_id) DO UPDATE SET note = excluded.note, created_at = excluded.created_at'),
    removeGrant: q('DELETE FROM grants WHERE account_id = ?'),
    allGrants: q('SELECT * FROM grants ORDER BY created_at'),
    setCustomer: q('UPDATE accounts SET stripe_customer = ?, updated_at = ? WHERE id = ?'),
    setHandle: q('UPDATE accounts SET handle = ?, updated_at = ? WHERE id = ?'),
    setPicture: q('UPDATE accounts SET picture_url = ?, updated_at = ? WHERE id = ?'),
    setSubscription: q('UPDATE accounts SET subscription_id = ?, subscription_status = ?, premium = ?, past_due_since = ?, updated_at = ? WHERE id = ?'),
    insertSession: q('INSERT INTO sessions (token_hash, account_id, kind, created_at, expires_at) VALUES (?, ?, ?, ?, ?)'),
    sessionByHash: q('SELECT * FROM sessions WHERE token_hash = ?'),
    deleteSession: q('DELETE FROM sessions WHERE token_hash = ?'),
    insertState: q('INSERT INTO oauth_states (state_hash, verifier, nonce, client, app_port, app_state, app_challenge, expires_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)'),
    takeState: q('DELETE FROM oauth_states WHERE state_hash = ? RETURNING *'),
    insertCode: q('INSERT INTO app_codes (code_hash, account_id, challenge, expires_at) VALUES (?, ?, ?, ?)'),
    takeCode: q('DELETE FROM app_codes WHERE code_hash = ? RETURNING *'),
    insertEvent: q('INSERT OR IGNORE INTO webhook_events (id, type, received_at) VALUES (?, ?, ?)'),
    deleteEvent: q('DELETE FROM webhook_events WHERE id = ?'),
    bucket: q('SELECT level, at FROM buckets WHERE account_id = ?'),
    setBucket: q('INSERT INTO buckets (account_id, level, at) VALUES (?, ?, ?) ON CONFLICT(account_id) DO UPDATE SET level = excluded.level, at = excluded.at'),
    addUsage: q(`INSERT INTO usage (account_id, day, requests, input_tokens, cached_tokens, cache_write_tokens, output_tokens, cost_usd, paced, overage_usd)
      VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
      ON CONFLICT(account_id, day) DO UPDATE SET
        requests = requests + excluded.requests,
        input_tokens = input_tokens + excluded.input_tokens,
        cached_tokens = cached_tokens + excluded.cached_tokens,
        cache_write_tokens = cache_write_tokens + excluded.cache_write_tokens,
        output_tokens = output_tokens + excluded.output_tokens,
        cost_usd = cost_usd + excluded.cost_usd,
        paced = paced + excluded.paced,
        overage_usd = overage_usd + excluded.overage_usd`),
    addReservation: q('INSERT INTO reservations (id, account_id, amount, created_at) VALUES (?, ?, ?, ?)'),
    takeReservation: q('DELETE FROM reservations WHERE id = ? RETURNING amount'),
    reservedFor: q('SELECT COALESCE(SUM(amount), 0) AS amount, COUNT(*) AS n FROM reservations WHERE account_id = ?'),
    reservations: q('SELECT id, account_id, amount, created_at FROM reservations ORDER BY created_at, id'),
    staleReservations: q('DELETE FROM reservations WHERE account_id = ? AND created_at < ? RETURNING amount'),
    takeReservationOf: q('DELETE FROM reservations WHERE id = ? AND account_id = ? RETURNING amount'),
    totals: q('SELECT COUNT(DISTINCT account_id) AS accounts, COALESCE(SUM(requests),0) AS requests, COALESCE(SUM(cost_usd),0) AS cost, COALESCE(SUM(overage_usd),0) AS overage, COALESCE(SUM(paced),0) AS paced FROM usage'),
    premiumCount: q('SELECT COUNT(*) AS n FROM accounts WHERE premium = 1'),
    grantCount: q('SELECT COUNT(*) AS n FROM grants'),
    rateHit: q(`INSERT INTO rate_windows (key, count, until) VALUES (?, 1, ?)
      ON CONFLICT(key) DO UPDATE SET
        count = CASE WHEN until <= ? THEN 1 ELSE count + 1 END,
        until = CASE WHEN until <= ? THEN ? ELSE until END
      RETURNING count`),
    leaseTake: q(`INSERT INTO leases (key, holder, until) VALUES (?, ?, ?)
      ON CONFLICT(key) DO UPDATE SET holder = excluded.holder, until = excluded.until
      WHERE leases.until <= ? OR leases.holder = excluded.holder
      RETURNING holder`),
    leaseRelease: q('DELETE FROM leases WHERE key = ? AND holder = ?'),
    purgeRates: q('DELETE FROM rate_windows WHERE until <= ?'),
    purgeLeases: q('DELETE FROM leases WHERE until <= ?'),
    purgeSticky: q('DELETE FROM sticky WHERE until <= ?'),
    providerCosts: q('SELECT provider, cost_usd FROM provider_costs WHERE month = ?'),
    addProviderCost: q('INSERT INTO provider_costs (month, provider, cost_usd) VALUES (?, ?, ?) ON CONFLICT(month, provider) DO UPDATE SET cost_usd = cost_usd + excluded.cost_usd'),
    accountProvider: q('SELECT provider, at FROM account_providers WHERE account_id = ?'),
    setAccountProvider: q('INSERT INTO account_providers (account_id, provider, at) VALUES (?, ?, ?) ON CONFLICT(account_id) DO UPDATE SET provider = excluded.provider, at = excluded.at'),
    purgeAccountProviders: q('DELETE FROM account_providers WHERE at < ?'),
    usageFor: q('SELECT * FROM usage WHERE account_id = ? ORDER BY day'),
    purge: q('DELETE FROM oauth_states WHERE expires_at < ?'),
    purgeCodes: q('DELETE FROM app_codes WHERE expires_at < ?'),
    purgeSessions: q('DELETE FROM sessions WHERE expires_at < ?'),
  };
  return {
    raw: db,
    /** Runs `fn` in one transaction: all of its writes happen, or none. */
    transaction: (fn) => {
      db.exec('BEGIN IMMEDIATE');
      try {
        const out = fn();
        db.exec('COMMIT');
        return out;
      } catch (error) {
        db.exec('ROLLBACK');
        throw error;
      }
    },
    close: () => db.close(),
    accountBySubject: (h) => s.accountBySubject.get(h) ?? null,
    accountById: (id) => s.accountById.get(id) ?? null,
    accountByCustomer: (c) => s.accountByCustomer.get(c) ?? null,
    insertAccount: (id, subjectHash, now) => s.insertAccount.run(id, subjectHash, now, now),
    setCustomer: (id, customer, now) => s.setCustomer.run(customer, now, id),
    /** `pastDueSince` (ms): when the renewal that left the subscription past_due failed; null otherwise. */
    setSubscription: (id, subscriptionId, status, premium, now, pastDueSince = null) => s.setSubscription.run(subscriptionId, status, premium ? 1 : 0, pastDueSince, now, id),
    insertSession: (hash, accountId, kind, now, expiresAt) => s.insertSession.run(hash, accountId, kind, now, expiresAt),
    sessionByHash: (h) => s.sessionByHash.get(h) ?? null,
    deleteSession: (h) => s.deleteSession.run(h),
    insertState: (r) => s.insertState.run(r.stateHash, r.verifier, r.nonce, r.client, r.appPort ?? null, r.appState ?? null, r.appChallenge ?? null, r.expiresAt),
    takeState: (h) => s.takeState.get(h) ?? null,
    insertCode: (hash, accountId, challenge, expiresAt) => s.insertCode.run(hash, accountId, challenge, expiresAt),
    takeCode: (h) => s.takeCode.get(h) ?? null,
    /** True when the event id is new (and is now recorded). */
    recordEvent: (id, type, now) => s.insertEvent.run(id, type, now).changes === 1,
    /** Premium given without Stripe: the grant of an account, or null. */
    grantFor: (accountId) => s.grantFor.get(accountId) ?? null,
    grant: (accountId, note, now) => s.putGrant.run(accountId, note, now),
    /** True when a grant was removed. */
    revokeGrant: (accountId) => s.removeGrant.run(accountId).changes === 1,
    grants: () => s.allGrants.all(),
    forgetEvent: (id) => s.deleteEvent.run(id),
    bucket: (accountId) => s.bucket.get(accountId) ?? null,
    setBucket: (accountId, level, at) => s.setBucket.run(accountId, level, at),
    addUsage: (accountId, day, u) =>
      s.addUsage.run(accountId, day, u.requests ?? 1, u.inputTokens ?? 0, u.cachedTokens ?? 0, u.cacheWriteTokens ?? 0, u.outputTokens ?? 0, u.costUsd ?? 0, u.paced ?? 0, u.overageUsd ?? 0),
    addReservation: (id, accountId, amount, at) => s.addReservation.run(id, accountId, amount, at),
    takeReservation: (id) => s.takeReservation.get(id)?.amount ?? null,
    reservedFor: (accountId) => s.reservedFor.get(accountId).amount,
    runningFor: (accountId) => s.reservedFor.get(accountId).n,
    reservations: () => s.reservations.all(),
    /** Counts for the owner (scripts/usage-report.mjs): no account ids, no content. */
    totals: () => {
      const t = s.totals.get();
      return { accounts: t.accounts, requests: t.requests, costUsd: t.cost, overageUsd: t.overage, paced: t.paced, premiumAccounts: s.premiumCount.get().n, grantedAccounts: s.grantCount.get().n };
    },
    usageFor: (accountId) => s.usageFor.all(accountId),
    purge: (now) => {
      s.purge.run(now);
      s.purgeCodes.run(now);
      s.purgeSessions.run(now);
      s.purgeRates.run(now);
      s.purgeLeases.run(now);
      s.purgeSticky.run(now);
      s.purgeAccountProviders.run(now - ACCOUNT_PROVIDER_KEEP_MS);
    },
    /** This month's cost per provider: { anthropic: usd, ... }. */
    providerCosts: (month) => Object.fromEntries(s.providerCosts.all(month).map((r) => [r.provider, r.cost_usd])),
    /** The provider an account's last request ran on, and when, or null. */
    accountProvider: (accountId) => {
      const r = s.accountProvider.get(accountId);
      return r ? { provider: r.provider, at: r.at } : null;
    },
    /** Adds a served request's cost to its provider's month, and keeps it as the account's last provider. */
    recordProvider: (accountId, provider, month, cost, now) => {
      if (!PROVIDER_NAMES.has(provider) || !/^\d{4}-\d{2}$/.test(month ?? '')) return;
      s.addProviderCost.run(month, provider, Math.max(0, Number(cost) || 0));
      s.setAccountProvider.run(accountId, provider, now);
    },
    /** The steps the store interface builds on (sqliteStore). */
    statements: s,
  };
}

export { StorageConflict };

/** The usage counts as the store takes them: camelCase in, the table's columns out. */
const usageRow = (u = {}) => ({
  requests: u.requests ?? 1,
  inputTokens: u.inputTokens ?? 0,
  cachedTokens: u.cachedTokens ?? 0,
  cacheWriteTokens: u.cacheWriteTokens ?? 0,
  outputTokens: u.outputTokens ?? 0,
  costUsd: u.costUsd ?? 0,
  paced: u.paced ?? 0,
  overageUsd: u.overageUsd ?? 0,
});

/**
 * The storage interface over SQLite: the same methods as the remote store,
 * every one async. Whole steps (reserve, settle, a recovery at start) run in
 * one transaction with the same math as op_reserve and op_settle in
 * services/cloud/sql/001_storage.sql (levelAt, the wait, the charge, the
 * overage). `db` is openDb's result.
 */
export function sqliteStore(db) {
  const s = db.statements;
  /** Charges `cost` in full at `now` (the level may go below zero); returns the new level. As flowship.charge. */
  const charge = (accountId, cost, now, rules) => {
    const level = levelAt(rules, db.bucket(accountId), now) - cost;
    db.setBucket(accountId, level, now);
    return level;
  };
  const sumFor = (accountId) => s.reservedFor.get(accountId);
  // Plain objects, as the remote store's JSON gives (node:sqlite rows have no prototype).
  const plain = (row) => (row ? { ...row } : null);
  const plainAll = (rows) => rows.map((r) => ({ ...r }));
  return {
    kind: 'sqlite',
    ping: async () => ({ ok: true }),
    accountBySubject: async (h) => plain(db.accountBySubject(h)),
    accountById: async (id) => plain(db.accountById(id)),
    accountByCustomer: async (c) => plain(db.accountByCustomer(c)),
    insertAccount: async (id, subjectHash, now) => {
      try {
        db.insertAccount(id, subjectHash, now);
      } catch (error) {
        if (/UNIQUE constraint/.test(String(error?.message))) throw new StorageConflict('insert_account');
        throw error;
      }
      return true;
    },
    setCustomer: async (id, customer, now) => s.setCustomer.run(customer, now, id).changes === 1,
    /** The username (lower case, checked by profile.mjs). A username another account has is a StorageConflict. As op_set_handle. */
    setHandle: async (id, handle, now) => {
      try {
        return s.setHandle.run(handle, now, id).changes === 1;
      } catch (error) {
        if (/UNIQUE constraint/.test(String(error?.message))) throw new StorageConflict('set_handle');
        throw error;
      }
    },
    /** The Google picture's address, or null. As op_set_picture. */
    setPicture: async (id, pictureUrl, now) => s.setPicture.run(pictureUrl ?? null, now, id).changes === 1,
    setSubscription: async (id, subscriptionId, status, premium, now, pastDueSince = null) => s.setSubscription.run(subscriptionId, status, premium ? 1 : 0, pastDueSince, now, id).changes === 1,
    grantFor: async (accountId) => plain(db.grantFor(accountId)),
    putGrant: async (accountId, note, now) => {
      db.grant(accountId, note, now);
      return true;
    },
    removeGrant: async (accountId) => db.revokeGrant(accountId),
    allGrants: async () => plainAll(db.grants()),
    insertSession: async (tokenHash, accountId, kind, now, expiresAt) => {
      db.insertSession(tokenHash, accountId, kind, now, expiresAt);
      return true;
    },
    sessionByHash: async (h) => plain(db.sessionByHash(h)),
    /** The session, its account, its grant and the account's pacing state, in one step. */
    sessionState: async (h, month) => {
      const session = db.sessionByHash(h);
      if (!session) return null;
      const r = sumFor(session.account_id);
      const bucket = db.bucket(session.account_id);
      // With the month (YYYY-MM): what each provider cost in it, and the account's last provider (the spread).
      const spread = month ? { providerCosts: db.providerCosts(month), provider: db.accountProvider(session.account_id) } : {};
      return { session: plain(session), account: plain(db.accountById(session.account_id)), grant: plain(db.grantFor(session.account_id)), bucket: bucket ? { level: bucket.level, at: bucket.at } : null, reserved: r.amount, running: r.n, ...spread };
    },
    deleteSession: async (h) => s.deleteSession.run(h).changes === 1,
    insertState: async (r) => {
      db.insertState(r);
      return true;
    },
    takeState: async (h) => plain(db.takeState(h)),
    insertCode: async (hash, accountId, challenge, expiresAt) => {
      db.insertCode(hash, accountId, challenge, expiresAt);
      return true;
    },
    takeCode: async (h) => plain(db.takeCode(h)),
    recordEvent: async (id, type, now) => db.recordEvent(id, type, now),
    forgetEvent: async (id) => s.deleteEvent.run(id).changes === 1,
    /**
     * One whole step, in one transaction: charges in full what a stopped
     * instance left running (reservations made before `staleBefore`), then
     * reserves `amount` when it fits. As op_reserve.
     */
    reserve: async ({ accountId, id, amount, now, capacity, refillPerMs, staleBefore }) => {
      if (!(amount >= 0) || !(refillPerMs > 0)) throw new Error('bad arguments');
      const rules = { capacity, refillPerMs };
      return db.transaction(() => {
        let recovered = 0;
        if (staleBefore !== undefined && staleBefore !== null) {
          for (const r of s.staleReservations.all(accountId, staleBefore)) {
            charge(accountId, r.amount, now, rules);
            recovered += 1;
          }
        }
        const level = levelAt(rules, db.bucket(accountId), now);
        const { amount: reserved, n: running } = sumFor(accountId);
        if (amount > capacity) return { ok: false, tooLarge: true, level, reserved, running, recovered };
        const need = Math.min(amount, capacity) - (level - reserved);
        if (need > 0) return { ok: false, waitMs: Math.ceil(need / refillPerMs), level, reserved, running, recovered };
        db.addReservation(id, accountId, amount, now);
        return { ok: true, id, level, reserved: reserved + amount, running: running + 1, recovered };
      });
    },
    /**
     * One whole step, in one transaction: removes the reservation and charges
     * (its real cost, or all of it when `actual` is null), and adds the day's
     * usage when given. Returns {charged, overage, level}, or null when the
     * reservation is gone. As op_settle.
     */
    settle: async ({ accountId, id, actual, now, capacity, refillPerMs, usage }) => {
      const rules = { capacity, refillPerMs };
      return db.transaction(() => {
        const taken = s.takeReservationOf.get(id, accountId);
        if (!taken) return null;
        const reserved = taken.amount;
        const cost = actual === null || actual === undefined ? reserved : Math.max(0, actual);
        const overage = Math.max(0, cost - reserved);
        const level = charge(accountId, cost, now, rules);
        if (usage) db.addUsage(accountId, usage.day, usageRow(usage));
        // A served request: what its provider is paid (with its fee) goes to that provider's month, and the
        // provider is the account's last.
        if (usage?.provider) db.recordProvider(accountId, usage.provider, String(usage.day).slice(0, 7), usage.providerCostUsd ?? cost, now);
        return { charged: cost, overage, level };
      });
    },
    addUsage: async (accountId, day, counts) => {
      db.addUsage(accountId, day, usageRow(counts));
      return true;
    },
    usageFor: async (accountId) => plainAll(db.usageFor(accountId)),
    totals: async () => db.totals(),
    /** True while `key` is within `max` tries in its window. As op_rate_hit. */
    rateHit: async (key, max, windowMs, now) => s.rateHit.get(key, now + windowMs, now, now, now + windowMs).count <= max,
    /** One holder at a time for `key`, until released or run out. As op_lease_take. */
    leaseTake: async (key, holder, ttlMs, now) => Boolean(s.leaseTake.get(key, holder, now + ttlMs, now)),
    leaseRelease: async (key, holder) => s.leaseRelease.run(key, holder).changes === 1,
    purge: async (now) => {
      db.purge(now);
      return true;
    },
    /**
     * SQLite only, at start: every reservation a stopped service left is
     * charged in full, each in one transaction (one instance owns the file).
     * The remote store has no such step: its reserve charges what is stale.
     */
    recoverAll: async ({ now, capacity, refillPerMs }) => {
      let n = 0;
      for (const r of db.reservations()) {
        const done = db.transaction(() => {
          if (!s.takeReservationOf.get(r.id, r.account_id)) return false;
          charge(r.account_id, r.amount, now, { capacity, refillPerMs });
          return true;
        });
        if (done) n += 1;
      }
      return n;
    },
    /**
     * The live test only (its token's role is "test"): removes every row whose id or key starts with `prefix`,
     * which must start with "test-". Returns how many were removed. As op_purge_test.
     */
    purgeTest: async (prefix) => {
      if (typeof prefix !== 'string' || !/^test-[A-Za-z0-9-]{8,60}$/.test(prefix)) throw new Error('bad arguments');
      const like = `${prefix}%`;
      let n = 0;
      const del = (sql, ...args) => (n += db.raw.prepare(sql).run(...args).changes);
      db.transaction(() => {
        del('DELETE FROM reservations WHERE account_id LIKE ? OR id LIKE ?', like, like);
        del('DELETE FROM buckets WHERE account_id LIKE ?', like);
        del('DELETE FROM usage WHERE account_id LIKE ?', like);
        del('DELETE FROM grants WHERE account_id LIKE ?', like);
        del('DELETE FROM sessions WHERE account_id LIKE ? OR token_hash LIKE ?', like, like);
        del('DELETE FROM app_codes WHERE account_id LIKE ? OR code_hash LIKE ?', like, like);
        del('DELETE FROM oauth_states WHERE state_hash LIKE ?', like);
        del('DELETE FROM webhook_events WHERE id LIKE ?', like);
        del('DELETE FROM rate_windows WHERE key LIKE ?', like);
        del('DELETE FROM leases WHERE key LIKE ?', like);
        del('DELETE FROM sticky WHERE key LIKE ?', like);
        del('DELETE FROM account_providers WHERE account_id LIKE ?', like);
        del('DELETE FROM accounts WHERE id LIKE ?', like);
      });
      return n;
    },
    close: async () => db.close(),
  };
}
