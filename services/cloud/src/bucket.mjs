// The pace bucket behind Premium's unlimited Agent and Flow usage.
//
// Each Premium account has a bucket counted in model cost (US dollars). It
// holds at most `capacity` (the burst) and refills at a steady rate. A request
// starts only when the bucket, minus what requests already running have
// reserved, holds the request's highest possible cost (its reservation). When
// it does not, the request waits for the refill: it is paced, never refused,
// and nothing is charged beyond the plan price.
//
// The bound: every request that reached the provider is charged its real cost
// when the usage is known, and its whole reservation when it is not (a client
// that went away, a provider that failed, a restart). A request starts only
// when the level minus every running reservation covers it, so as long as the
// real cost is within the reservation the level never goes below zero and an
// account is charged at most capacity + refill * T over any period T. The
// reservation is an estimate (meter.reservationFor), so a request may bill more
// than it: that excess, the overage, is charged in full, takes the level below
// zero, and later requests wait until the refill has paid it back. No request
// starts while the level is below its reservation, so only the requests that
// were already running can add overage on top, and a size limit gives each a
// ceiling (meter.overageCeiling): over any period T the charge is at most
// capacity + refill * T + (requests that can run at once) * that ceiling.
//
// Reservations are kept by the store (the database in the service), so a
// restart finds them and charges them in full.

import { randomUUID } from 'node:crypto';

const DAY_MS = 86_400_000;

export function bucketRules({ capacityUsd = 1, refillUsdPerMonth = 8, monthDays = 31 } = {}) {
  if (!(capacityUsd > 0) || !(refillUsdPerMonth > 0) || !(monthDays > 0)) throw new Error('Bucket rules must be positive.');
  return {
    capacity: capacityUsd,
    refillPerMs: refillUsdPerMonth / (monthDays * DAY_MS),
    refillUsdPerMonth,
    monthDays,
    /** The most one account can be charged in `ms` milliseconds (overages aside). */
    boundFor: (ms) => capacityUsd + (refillUsdPerMonth / (monthDays * DAY_MS)) * ms,
    /** The most one account can be charged in a month (overages aside). */
    monthlyBound: capacityUsd + refillUsdPerMonth,
  };
}

/** The level at `now`, after refilling from `state` (never above capacity). */
export function levelAt(rules, state, now) {
  if (!state) return rules.capacity;
  const elapsed = Math.max(0, now - state.at);
  return Math.min(rules.capacity, state.level + elapsed * rules.refillPerMs);
}

/**
 * Pacing for many accounts. The store keeps the levels and the running
 * reservations: `get(account)`, `set(account, level, at)`,
 * `addReservation(id, account, amount, at)`, `takeReservation(id)` (removes it
 * and returns its amount, or null when it is gone), `reservedFor(account)`,
 * `runningFor(account)` and `transaction(fn)`.
 */
export class Pacer {
  constructor(rules, store, now = () => Date.now()) {
    this.rules = rules;
    this.store = store;
    this.now = now;
    this.spent = new Map(); // accountId -> total charged (stats and tests)
  }

  reserved(accountId) {
    return this.store.reservedFor(accountId);
  }

  /** What a new request may use right now: the level minus running reservations. */
  available(accountId) {
    return levelAt(this.rules, this.store.get(accountId), this.now()) - this.reserved(accountId);
  }

  /** Share of the burst available now, 0 to 1. */
  fraction(accountId) {
    return Math.max(0, Math.min(1, this.available(accountId) / this.rules.capacity));
  }

  running(accountId) {
    return this.store.runningFor(accountId);
  }

  /** Milliseconds until `amount` fits (0 when it fits now). */
  waitFor(accountId, amount) {
    const need = Math.min(amount, this.rules.capacity) - this.available(accountId);
    return need <= 0 ? 0 : Math.ceil(need / this.rules.refillPerMs);
  }

  /**
   * Reserves `amount` when it fits. Returns {ok: true, id} or {ok: false, waitMs}.
   * A request larger than the whole burst would never fit; such requests are
   * refused before reaching here (see meter.reservationFor), so this cannot stall.
   */
  reserve(accountId, amount) {
    if (!(amount >= 0)) throw new Error('A reservation must be zero or more.');
    if (amount > this.rules.capacity) return { ok: false, waitMs: Infinity, tooLarge: true };
    const wait = this.waitFor(accountId, amount);
    if (wait > 0) return { ok: false, waitMs: wait };
    const id = randomUUID();
    this.store.addReservation(id, accountId, amount, this.now());
    return { ok: true, id };
  }

  /** Charges `charge` in full: the level may go below zero, and then later requests wait for the refill to pay it back. */
  #charge(accountId, charge) {
    const now = this.now();
    const before = levelAt(this.rules, this.store.get(accountId), now);
    const level = before - charge;
    this.store.set(accountId, level, now);
    this.spent.set(accountId, (this.spent.get(accountId) ?? 0) + charge);
    return level;
  }

  /**
   * Settles a finished request, in one transaction (removing the reservation
   * and charging happen together or not at all). `actual` is its real cost, or
   * null when the usage never arrived (then the whole reservation is charged).
   * A cost above the reservation is charged in full; the excess is returned as
   * `overage` for the record. Returns {charged, overage, level}, or null when
   * the reservation was already charged in full (by a restart).
   */
  settle(accountId, id, actual) {
    return this.store.transaction(() => {
      const reserved = this.store.takeReservation(id);
      if (reserved === null) return null;
      const cost = actual === null || actual === undefined ? reserved : Math.max(0, actual);
      const overage = Math.max(0, cost - reserved);
      const level = this.#charge(accountId, cost);
      return { charged: cost, overage, level };
    });
  }
}

/** A store that keeps levels and reservations in memory (tests and the pricing simulation). */
export function memoryStore() {
  const levels = new Map();
  const held = new Map(); // id -> {id, account_id, amount, at}
  const forAccount = (a) => [...held.values()].filter((r) => r.account_id === a);
  return {
    get: (id) => levels.get(id) ?? null,
    set: (id, level, at) => levels.set(id, { level, at }),
    addReservation: (id, account, amount, at) => held.set(id, { id, account_id: account, amount, at }),
    takeReservation: (id) => {
      const r = held.get(id);
      if (!r) return null;
      held.delete(id);
      return r.amount;
    },
    reservedFor: (a) => forAccount(a).reduce((s, r) => s + r.amount, 0),
    runningFor: (a) => forAccount(a).length,
    reservations: () => [...held.values()],
    // In memory a step cannot be interrupted half way, so this simply runs it.
    transaction: (fn) => fn(),
  };
}
