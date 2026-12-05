// One storage scenario through every method of the store interface (but
// purge_test, which the live test runs at its end), with a
// fixed clock, so two stores can be compared step by step: the SQLite store
// and the remote store (through the local stand-in of the door, and, in
// remote-live.test.mjs, through the real database). Every id starts with
// `prefix` (which starts with "test-"). Times are in late 2023, so every row
// with a time limit has run out long before today's purge removes it.

import { StorageConflict } from '../src/store.mjs';

/** The fixed clock: 2023-11-14, in milliseconds. */
export const T0 = 1_700_000_000_000;
const MIN = 60_000;
/** Pacing in the scenario: a $1 burst and $1 a day. */
const PACE = { capacity: 1, refillPerMs: 1 / 86_400_000 };

/** A value made comparable: plain JSON, numbers to 12 significant digits. */
export function normalize(value) {
  return JSON.parse(JSON.stringify(value ?? null), (_, v) => (typeof v === 'number' && !Number.isInteger(v) ? Number(v.toPrecision(12)) : v));
}

/**
 * Runs the scenario on `store` and returns [[step, result], ...]. Global reads
 * (every reservation, every grant) keep only this run's rows; totals is not
 * compared (another product's rows may count).
 */
export async function storeScenario(store, prefix) {
  if (!prefix.startsWith('test-')) throw new Error('scenario ids must start with test-');
  const id = (s) => `${prefix}${s}`;
  const out = [];
  const step = async (name, fn) => {
    let value;
    try {
      value = await fn();
    } catch (error) {
      value = error instanceof StorageConflict ? 'conflict' : `error ${error?.status ?? error?.message}`;
    }
    out.push([name, normalize(value)]);
    return value;
  };
  const acc = id('acct-1');
  const mine = (rows) => rows.filter((r) => String(r.account_id ?? r.id).startsWith(prefix));

  await step('ping', () => store.ping());
  // Accounts
  await step('insert_account', () => store.insertAccount(acc, id('subject-1'), T0));
  await step('insert_account, same subject', () => store.insertAccount(id('acct-2'), id('subject-1'), T0));
  await step('account_by_subject', () => store.accountBySubject(id('subject-1')));
  await step('account_by_subject, none', () => store.accountBySubject(id('subject-none')));
  await step('set_customer', () => store.setCustomer(acc, id('cus-1'), T0 + 1));
  await step('account_by_customer', () => store.accountByCustomer(id('cus-1')));
  await step('set_subscription, past due', () => store.setSubscription(acc, id('sub-1'), 'past_due', true, T0 + 2, T0 - 1000));
  await step('account_by_id', () => store.accountById(acc));
  await step('set_subscription, active', () => store.setSubscription(acc, id('sub-1'), 'active', true, T0 + 3, null));
  await step('set_customer, unknown account', () => store.setCustomer(id('acct-none'), id('cus-x'), T0));
  // Grants
  await step('grant_for, none', () => store.grantFor(acc));
  await step('put_grant', () => store.putGrant(acc, 'Scenario grant', T0 + 4));
  await step('grant_for', () => store.grantFor(acc));
  await step('put_grant, again with a new note', () => store.putGrant(acc, 'Scenario grant, renewed', T0 + 5));
  await step('all_grants, this run', async () => mine(await store.allGrants()));
  // Sessions
  await step('insert_session', () => store.insertSession(id('session-1'), acc, 'app', T0, T0 + 90 * 86_400_000));
  await step('session_by_hash', () => store.sessionByHash(id('session-1')));
  await step('session_state, no bucket yet', () => store.sessionState(id('session-1')));
  await step('session_state, none', () => store.sessionState(id('session-none')));
  // Sign-in states and app codes: taken once
  await step('insert_state', () => store.insertState({ stateHash: id('state-1'), verifier: 'v'.repeat(48), nonce: 'n'.repeat(16), client: 'app', appPort: 53682, appState: 'appstate-0123456789abcdef', appChallenge: 'c'.repeat(43), expiresAt: T0 + 10 * MIN }));
  await step('take_state', () => store.takeState(id('state-1')));
  await step('take_state, again', () => store.takeState(id('state-1')));
  await step('insert_code', () => store.insertCode(id('code-1'), acc, 'c'.repeat(43), T0 + 2 * MIN));
  await step('take_code', () => store.takeCode(id('code-1')));
  await step('take_code, again', () => store.takeCode(id('code-1')));
  // Webhook events
  await step('record_event', () => store.recordEvent(id('evt-1'), 'invoice.paid', T0));
  await step('record_event, again', () => store.recordEvent(id('evt-1'), 'invoice.paid', T0 + 1));
  await step('forget_event', () => store.forgetEvent(id('evt-1')));
  await step('record_event, after forgetting', () => store.recordEvent(id('evt-1'), 'invoice.paid', T0 + 2));
  // Pacing: whole steps (the only pacing ops the service's token may run)
  await step('reserve 0.3', () => store.reserve({ accountId: acc, id: id('r-1'), amount: 0.3, now: T0 + MIN, ...PACE }));
  await step('reserve 0.3, a second', () => store.reserve({ accountId: acc, id: id('r-2'), amount: 0.3, now: T0 + MIN, ...PACE }));
  await step('reserve 0.5, must wait', () => store.reserve({ accountId: acc, id: id('r-3'), amount: 0.5, now: T0 + MIN, ...PACE }));
  await step('reserve 1.5, too large', () => store.reserve({ accountId: acc, id: id('r-4'), amount: 1.5, now: T0 + MIN, ...PACE }));
  await step('session_state, two running', () => store.sessionState(id('session-1')));
  const day = '2023-11-14';
  await step('settle r-1, above its reservation, with usage', () =>
    store.settle({ accountId: acc, id: id('r-1'), actual: 0.45, now: T0 + 2 * MIN, ...PACE, usage: { day, requests: 1, inputTokens: 1200, cachedTokens: 300, cacheWriteTokens: 100, outputTokens: 150, costUsd: 0.45, overageUsd: 0.15, paced: 0 } }),
  );
  await step('settle r-1, again', () => store.settle({ accountId: acc, id: id('r-1'), actual: 0.45, now: T0 + 2 * MIN, ...PACE }));
  await step('settle r-2, usage never arrived', () => store.settle({ accountId: acc, id: id('r-2'), actual: null, now: T0 + 3 * MIN, ...PACE, usage: { day, requests: 1, costUsd: 0.3, paced: 1 } }));
  await step('session_state, after two charges', () => store.sessionState(id('session-1')));
  // What a stopped instance left running: charged in full at a later reserve with staleBefore.
  await step('reserve 0.05, left running by a stopped instance', () => store.reserve({ accountId: acc, id: id('r-stale'), amount: 0.05, now: T0 + 40 * MIN, ...PACE }));
  await step('reserve 0.5 after the refill, must still wait', () => store.reserve({ accountId: acc, id: id('r-5'), amount: 0.5, now: T0 + 60 * MIN, ...PACE }));
  await step('reserve 0.01, charging what is stale', () => store.reserve({ accountId: acc, id: id('r-6'), amount: 0.01, now: T0 + 61 * MIN, ...PACE, staleBefore: T0 + 61 * MIN - 20 * MIN }));
  // A slot above the account's limit is given back by a settle of nothing (no cost, no usage).
  await step('settle r-6, given back', () => store.settle({ accountId: acc, id: id('r-6'), actual: 0, now: T0 + 61 * MIN, ...PACE }));
  await step('settle r-6, again', () => store.settle({ accountId: acc, id: id('r-6'), actual: 0, now: T0 + 61 * MIN, ...PACE }));
  await step('session_state, nothing running', () => store.sessionState(id('session-1')));
  await step('add_usage, paced', () => store.addUsage(acc, day, { requests: 0, paced: 1 }));
  await step('add_usage, another day', () => store.addUsage(acc, '2023-11-15', { requests: 2, inputTokens: 10, outputTokens: 20, costUsd: 0.002 }));
  await step('usage_for', () => store.usageFor(acc));
  // The limiter: at most 2 in a 10-minute window, keyed by a hash.
  const key = id('rate-0123456789abcdef');
  await step('rate_hit 1', () => store.rateHit(key, 2, 10 * MIN, T0));
  await step('rate_hit 2', () => store.rateHit(key, 2, 10 * MIN, T0 + 1));
  await step('rate_hit 3, over', () => store.rateHit(key, 2, 10 * MIN, T0 + 2));
  await step('rate_hit, a new window', () => store.rateHit(key, 2, 10 * MIN, T0 + 10 * MIN));
  // The billing lease
  const lease = id('lease-billing');
  await step('lease_take a', () => store.leaseTake(lease, 'holder-a', MIN, T0));
  await step('lease_take b, held', () => store.leaseTake(lease, 'holder-b', MIN, T0 + 1000));
  await step('lease_take a, again', () => store.leaseTake(lease, 'holder-a', MIN, T0 + 2000));
  await step('lease_release b, not its holder', () => store.leaseRelease(lease, 'holder-b'));
  await step('lease_take b, after it ran out', () => store.leaseTake(lease, 'holder-b', MIN, T0 + 2000 + MIN));
  await step('lease_release b', () => store.leaseRelease(lease, 'holder-b'));
  await step('lease_take a, after the release', () => store.leaseTake(lease, 'holder-a', MIN, T0 + 3 * MIN));
  // Cleaning up what has an op for it.
  await step('remove_grant', () => store.removeGrant(acc));
  await step('remove_grant, again', () => store.removeGrant(acc));
  await step('delete_session', () => store.deleteSession(id('session-1')));
  await step('session_state, deleted', () => store.sessionState(id('session-1')));
  await step('forget_event, cleanup', () => store.forgetEvent(id('evt-1')));
  await step('lease_release a, cleanup', () => store.leaseRelease(lease, 'holder-a'));
  // What is left (the account, its bucket and usage rows, the expired rate window) goes with purge_test,
  // which only the live test's token may run (remote-live.test.mjs).
  return { steps: out };
}
