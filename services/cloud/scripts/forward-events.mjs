#!/usr/bin/env node
// A local stand-in for `stripe listen`, for when the Stripe CLI cannot be
// installed. FOR LOCAL TEST MODE ONLY: a live key, or STRIPE_LIVE=yes, is
// refused before anything is sent.
//   node --env-file=.env services/cloud/scripts/forward-events.mjs
//
// Every 2 seconds it reads new events from Stripe's events API (the types the
// service handles, with the service's pinned API version) and delivers each
// one, once and in the order created, to the local service's webhook address,
// signed with STRIPE_WEBHOOK_SECRET as Stripe would sign it. It stops on Ctrl+C.
// At its start it also delivers the events of the OVERLAP_SECONDS (five minutes)
// before it, so a short stop loses nothing; events older than that at its
// start are not delivered.
// Nothing is skipped while it runs: each round reads every page, reaches back
// OVERLAP_SECONDS before the newest event it delivered (an event Stripe lists
// late, with an earlier time, is still found), and remembers the ids it
// delivered so none goes twice. A delivery that fails, or that the local
// address answers with a redirect (never followed), is tried again next round.
// It only ever delivers to this Mac (127.0.0.1, localhost or [::1]).
//
// A hosted service uses Stripe's real webhooks (docs/flow-upgrade/owner-steps-paid.md,
// "Going live"), never this script.

import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { STRIPE_API_VERSION, isLiveStripeKey, isTestStripeKey } from '../src/config.mjs';
import { WEBHOOK_EVENTS, signPayload, stripeClient } from '../src/stripe.mjs';

/** The webhook address, only on this Mac. Throws for anything else. */
export function localTarget(url) {
  const u = new URL(url);
  if (u.protocol !== 'http:' || !['127.0.0.1', 'localhost', '[::1]'].includes(u.hostname) || u.username || u.password) {
    throw new Error(`Refused: events are only delivered to the local service (http://127.0.0.1:<port>), not ${u.origin}.`);
  }
  return u.toString();
}

/**
 * How far back each round reads, in seconds, before the newest event already
 * delivered. Stripe can list an event a moment after a later one; anything
 * listed within this time of the newest delivered event is still delivered.
 */
export const OVERLAP_SECONDS = 300;

/**
 * The forwarder. `stripe` is a Stripe client (stripe.mjs), `fetch` sends the
 * deliveries, `now` is the clock (ms), `log` prints one line.
 */
export function createForwarder({ secretKey, webhookSecret, target, stripe, live = '', fetch: fetchImpl = fetch, now = () => Date.now(), log = () => {} }) {
  if (isLiveStripeKey(secretKey)) throw new Error('Refused: STRIPE_SECRET_KEY is a live key. This runs in Stripe test mode only.');
  if (live === 'yes') throw new Error('Refused: STRIPE_LIVE=yes is set. This runs in local Stripe test mode only; a live service gets Stripe\u2019s own webhooks.');
  if (!isTestStripeKey(secretKey)) throw new Error('STRIPE_SECRET_KEY is missing or is not a test key (sk_test_ or rk_test_).');
  if (!webhookSecret) throw new Error('STRIPE_WEBHOOK_SECRET is not set.');
  const to = localTarget(target);
  const client = stripe ?? stripeClient({ secretKey, version: STRIPE_API_VERSION });
  // The newest `created` among the events delivered (seconds), at least the start time.
  let newest = Math.floor(now() / 1000);
  // Ids already delivered, with their `created`. An id is forgotten only once
  // it is older than every later round reads.
  const seen = new Map();
  let count = 0;

  /** The oldest `created` a round reads: the overlap before the newest event. */
  const since = () => newest - OVERLAP_SECONDS;

  /**
   * Events not yet delivered, in the order created. Stripe lists newest first,
   * a page at a time: every page is read, so none is left out however many
   * there are. Within one second, Stripe's own order is kept.
   */
  const fresh = async () => {
    const from = since();
    for (const [id, created] of seen) if (created < from) seen.delete(id);
    const listed = new Map();
    let after;
    for (;;) {
      const res = await client.request('GET', '/v1/events', { types: WEBHOOK_EVENTS, created: { gte: from }, limit: 100, starting_after: after });
      const data = res.data ?? [];
      const before = listed.size;
      for (const e of data) if (!listed.has(e.id)) listed.set(e.id, e);
      // The last page, or a page with nothing new (a list that repeats itself cannot loop forever).
      if (!res.has_more || listed.size === before) break;
      after = data[data.length - 1].id;
    }
    // Oldest first. A stable sort: events of the same second keep Stripe's own order.
    return [...listed.values()]
      .reverse()
      .filter((e) => !seen.has(e.id))
      .sort((a, b) => a.created - b.created);
  };

  /** Remembers an event as delivered. */
  const remember = (event) => {
    seen.set(event.id, event.created);
    if (event.created > newest) newest = event.created;
  };

  /** One round: delivers what is new, in order, and stops at the first failure (tried again next round). */
  const poll = async () => {
    for (const event of await fresh()) {
      const payload = JSON.stringify(event);
      let status = 0;
      try {
        // A redirect is never followed: whatever answers on the local port must not send the signed event elsewhere.
        const res = await fetchImpl(to, { method: 'POST', redirect: 'manual', headers: { 'content-type': 'application/json', 'stripe-signature': signPayload(payload, webhookSecret, Math.floor(now() / 1000)) }, body: payload, signal: AbortSignal.timeout(15_000) });
        status = res.status;
        await res.arrayBuffer().catch(() => {});
      } catch {
        status = 0;
      }
      if (status < 200 || status >= 300) {
        const why = !status ? 'the service did not answer' : status >= 300 && status < 400 ? `the local address answered with a redirect (${status}), which is never followed` : `the service answered ${status}`;
        log(`Could not deliver ${event.type} ${event.id} (${why}). Trying again in 2 seconds.`);
        return;
      }
      remember(event);
      count += 1;
      log(`Delivered ${event.type} ${event.id}.`);
    }
  };

  /**
   * Checks that Stripe answers with this key. The events of the five minutes
   * before the start are delivered by the first round; older ones never are.
   */
  const start = async () => {
    await fresh();
  };

  return { start, poll, target: to, delivered: () => count };
}

async function main() {
  if (process.env.STRIPE_LIVE?.trim() === 'yes') {
    console.error('Refused: STRIPE_LIVE=yes is set. This runs in local Stripe test mode only; a live service gets Stripe\u2019s own webhooks.');
    process.exit(1);
  }
  const key = process.env.STRIPE_SECRET_KEY?.trim() ?? '';
  if (isLiveStripeKey(key)) {
    console.error('Refused: STRIPE_SECRET_KEY is a live key. This runs in Stripe test mode only.');
    process.exit(1);
  }
  if (!isTestStripeKey(key)) {
    console.error('STRIPE_SECRET_KEY is not set: run sh scripts/stripe-test-key.sh to save your Stripe test key in .env, then start this again.');
    process.exit(2);
  }
  const secret = process.env.STRIPE_WEBHOOK_SECRET?.split(',')[0]?.trim() ?? '';
  if (!secret) {
    console.error('STRIPE_WEBHOOK_SECRET is not set: add a line STRIPE_WEBHOOK_SECRET=whsec_local_ followed by any long random letters to .env (sh scripts/stripe-test-key.sh writes one when it saves your key), and use the same .env for the service and for this.');
    process.exit(2);
  }
  const port = Number(process.env.PORT) || 8787;
  let forwarder;
  try {
    forwarder = createForwarder({ secretKey: key, webhookSecret: secret, live: process.env.STRIPE_LIVE?.trim(), target: process.env.FORWARD_TO || `http://127.0.0.1:${port}/stripe/webhook`, log: (line) => console.log(line) });
  } catch (error) {
    console.error(error.message);
    process.exit(1);
  }
  let stopping = false;
  const stop = () => {
    if (stopping) return;
    stopping = true;
    console.log(`Stopped. Delivered ${forwarder.delivered()} event${forwarder.delivered() === 1 ? '' : 's'}.`);
    process.exit(0);
  };
  process.on('SIGINT', stop);
  process.on('SIGTERM', stop);
  try {
    await forwarder.start();
  } catch {
    console.error('Could not read events from Stripe. Check the network and the test key, then start this again.');
    process.exit(1);
  }
  console.log(`Forwarding Stripe test-mode events to ${forwarder.target}, from five minutes ago on. Press Ctrl+C to stop.`);
  while (!stopping) {
    try {
      await forwarder.poll();
    } catch {
      console.log('Could not read events from Stripe. Trying again in 2 seconds.');
    }
    await delay(2000);
  }
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) await main();
