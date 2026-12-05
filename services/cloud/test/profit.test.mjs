// Check 8.14, the profit rule (lead decision L29): Premium stays $12 a month,
// tax on top. Every payment fee is counted (the card fee at its highest, and
// Managed Payments' 3.5 percent whether it is on or off), each on the price
// with the highest tax rate assumed, and the most one subscriber can cost in
// models for each month paid (burst, a month's refill, the refill of the grace
// days after a failed renewal, and the largest overages, with the provider's
// fee) is at most 60 percent of what is left after the payment fees. There is
// no reserve line: the rest is the margin. The report says it in plain words.
//   node --test services/cloud/test/profit.test.mjs

import './guard.mjs';
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { PLAN } from '../src/plan.mjs';
import { loadConfig } from '../src/config.mjs';
import { calculate } from '../src/pricing.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const r = calculate();

test('the price stays $12 a month, and every fee is counted at its highest, on the price with the highest tax', () => {
  assert.equal(PLAN.priceUsd, 12);
  // The card and Managed Payments fees may be taken on the total with tax: the highest rate assumed (docs/pricing.md).
  assert.equal(PLAN.highestTaxRate, 0.27);
  assert.ok(Math.abs(r.charged - 12 * 1.27) < 1e-12, 'the fees are counted on $15.24');
  const s = r.snapshot.stripe;
  assert.ok(Math.abs(r.stripeWorst - (12 * 1.27 * (s.cardPercent + s.internationalCardPercent + s.currencyConversionPercent + s.billingPercent) + s.cardFixedUsd)) < 1e-12);
  assert.ok(Math.abs(r.stripeExpected - (12 * 1.27 * (s.cardPercent + s.billingPercent) + s.cardFixedUsd)) < 1e-12);
  assert.equal(PLAN.managedPaymentsPercent, 0.035);
  assert.ok(Math.abs(r.managedPayments - 12 * 1.27 * 0.035) < 1e-12, 'Managed Payments, 3.5 percent of $15.24');
  assert.equal(loadConfig({}).stripe.managedPayments, false, 'counted although it is off by default');
  assert.ok(Math.abs(r.leftWorst - (12 - r.stripeWorst - r.managedPayments)) < 1e-12);
  assert.equal(PLAN.reservePercent, undefined, 'no separate reserve line');
  assert.equal(r.reserve, undefined);
});

test('the rule: the worst month paid in models, grace included, with the provider fee, is at most 60 percent of what is left', () => {
  assert.equal(PLAN.modelShareMax, 0.6);
  const { capacityUsd, refillUsdPerMonth, monthDays } = PLAN.bucket;
  // Renew, fail, buy again: each $12 gives a month and the grace days after the failed renewal.
  const worstOf = (refill, graceDays) => (capacityUsd + (refill * (monthDays + graceDays)) / monthDays + r.inFlight * r.largestOverage) * (1 + r.upstreamFee);
  assert.ok(Math.abs(r.graceRefill - (refillUsdPerMonth * PLAN.pastDueGraceDays) / monthDays) < 1e-12);
  assert.ok(Math.abs(worstOf(refillUsdPerMonth, PLAN.pastDueGraceDays) - r.worstPaid) < 1e-12);
  assert.ok(r.worstPaid <= 0.6 * r.leftWorst, `${r.worstPaid} <= 60 percent of ${r.leftWorst}`);
  assert.ok(r.businessWorst > 0 && Math.abs(r.businessWorst - (r.leftWorst - r.worstPaid)) < 1e-12);
  // The 15-day grace broke the rule (review item 1): 46 days of allowance per $12.
  assert.ok(worstOf(refillUsdPerMonth, 15) > 0.6 * r.leftWorst, 'a 15-day grace would break the rule');
  // Both are set close to the rule, not far below it: a quarter dollar more refill, or one more grace day, breaks it.
  assert.ok(worstOf(refillUsdPerMonth + 0.25, PLAN.pastDueGraceDays) > 0.6 * r.leftWorst, 'refill');
  assert.ok(worstOf(refillUsdPerMonth, PLAN.pastDueGraceDays + 1) > 0.6 * r.leftWorst, 'grace');
  const check = r.checks.find(([what]) => what.startsWith('Profit rule'));
  assert.equal(check?.[1], true);
});

test('the expected month leaves money for the business, with and without caching, and is never paced', () => {
  for (const [sim, paid, left] of [
    [r.expectedPlain, r.expectedPaidPlain, r.businessExpectedPlain],
    [r.expectedCached, r.expectedPaidCached, r.businessExpectedCached],
  ]) {
    assert.ok(Math.abs(paid - sim.cost * (1 + r.upstreamFee)) < 1e-12);
    assert.ok(left > r.businessWorst, 'a usual month leaves more than the worst case');
    assert.equal(sim.paced, 0);
    // Fast first: the strong tier only for the planning turn and the escalations the app asks for.
    assert.ok(sim.strongShare > 0.05 && sim.strongShare < 0.2, `${sim.strongShare}`);
  }
  assert.ok(r.checks.every(([, ok]) => ok), JSON.stringify(r.checks.filter(([, ok]) => !ok)));
});

test('the report says it in plain words, and --check passes', () => {
  const run = spawnSync(process.execPath, [join(here, '..', 'scripts', 'pricing.mjs')], { encoding: 'utf8', timeout: 60_000 });
  assert.equal(run.status, 0, run.stderr);
  const usd = (n) => `$${n.toFixed(2)}`;
  for (const words of [
    `FlowShip Premium: $12.00 a month, tax added on top where it applies.`,
    `Card fee, highest case`,
    `Managed Payments, 3.5%`,
    `Fees on $15.24: the price with the highest tax rate assumed (27%)`,
    `Refill of the ${PLAN.pastDueGraceDays} grace days after a failed renewal`,
    `Left after the payment fees`,
    `At most 60 percent of that may go to models`,
    `Model cost at most`,
    `Left for the business, at least`,
    `Left for the business, with a usual card: ${usd(r.businessExpectedPlain)}`,
    `Left for the business, with a usual card: ${usd(r.businessExpectedCached)}`,
    `Heavy use means more than about`,
    'PASS  Profit rule',
  ]) {
    assert.ok(run.stdout.includes(words), words);
  }
  assert.doesNotMatch(run.stdout, /Reserve/);
  const check = spawnSync(process.execPath, [join(here, '..', 'scripts', 'pricing.mjs'), '--check'], { encoding: 'utf8', timeout: 60_000 });
  assert.equal(check.status, 0, check.stdout.split('\n').filter((l) => l.startsWith('FAIL') || l.includes('COPY')).join('\n'));
});
