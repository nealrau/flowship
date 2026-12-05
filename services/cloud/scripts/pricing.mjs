#!/usr/bin/env node
// The Premium pricing calculation (checks 8.4 and 8.14). It runs offline from
// the dated price snapshot in services/cloud/pricing and says, in plain words:
// the price, each fee, the model cost in the worst case and in the expected
// month, and what is left for the business in each; the profit rule (the worst
// case is at most 60 percent of what is left after the payment fees); what a
// day holds; and how long each step waits once the allowance is used up. It
// also checks that the site, docs/pricing.md, the plan list and the app's
// Account screen show these numbers.
//   node services/cloud/scripts/pricing.mjs            print the calculation
//   node services/cloud/scripts/pricing.mjs --check    also exit 1 if a check fails or the copy differs
//   node services/cloud/scripts/pricing.mjs --doc      the lines docs/pricing.md must hold, word for word
//   node services/cloud/scripts/pricing.mjs --json     the numbers as JSON

import { PLAN } from '../src/plan.mjs';
import { calculate, copyProblems, docLines } from '../src/pricing.mjs';

const args = process.argv.slice(2);
const r = calculate();
const doc = docLines(r);
const problems = copyProblems(r.copy, undefined, r.table, doc);
const checks = [...r.checks, ['The site, the doc, the plan list and the app show the calculation’s numbers', problems.length === 0]];

const usd = (n, digits = 2) => `$${n.toFixed(digits)}`;
const pct = (n) => `${Number((n * 100).toFixed(1))}%`;
const row = (label, value, note = '') => `  ${label.padEnd(52)}${value.padStart(8)}${note ? `   ${note}` : ''}`;

if (args.includes('--json')) {
  const { snapshot, ...rest } = r;
  console.log(JSON.stringify({ ...rest, snapshot: snapshot.fetchedAt, checks: checks.map(([what, ok]) => ({ what, ok })), copyProblems: problems }, null, 2));
} else if (args.includes('--doc')) {
  console.log([...doc.money, '', ...doc.worst, '', ...doc.expected, '', doc.oneLine, '', doc.usual, '', doc.bound].join('\n'));
} else {
  const s = r.snapshot.stripe;
  const { perDay: pd, waits: w, copy } = r;
  const u = PLAN.usualDay;
  const share = `${Math.round(PLAN.modelShareMax * 100)} percent`;
  const lines = [
    `FlowShip Premium: ${usd(r.price)} a month, tax added on top where it applies. Prices from the snapshot of ${r.snapshot.fetchedAt}.`,
    `Models: ${r.strong} (the strong tier: plans and hard moments), ${r.economical} (the fast tier: the step-by-step work). All cache prompts; each figure is at the most expensive model of its tier.`,
    '',
    'Money in, per subscriber and month',
    row('Price', usd(r.price)),
    `  Fees on ${usd(r.charged)}: the price with the highest tax rate assumed (${pct(PLAN.highestTaxRate)})`,
    row('Card fee, highest case', `-${usd(r.stripeWorst)}`, `${pct(s.cardPercent)} + ${pct(s.internationalCardPercent)} foreign card + ${pct(s.currencyConversionPercent)} conversion + ${pct(s.billingPercent)} Billing + ${usd(s.cardFixedUsd)} (a usual card: ${usd(r.stripeExpected)})`),
    row(`Managed Payments, ${pct(PLAN.managedPaymentsPercent)}`, `-${usd(r.managedPayments)}`, 'always counted, on or off'),
    row('Left after the payment fees', usd(r.leftWorst)),
    row(`At most ${share} of that may go to models`, usd(r.modelCap)),
    '',
    'Worst case for each month paid: one subscriber who never stops, any models, and a renewal that fails',
    row('Bucket burst', usd(PLAN.bucket.capacityUsd)),
    row(`Refill, ${usd(r.refillPerDay, 3)} a day for ${PLAN.bucket.monthDays} days`, usd(PLAN.bucket.refillUsdPerMonth)),
    row(`Refill of the ${PLAN.pastDueGraceDays} grace days after a failed renewal`, usd(r.graceRefill)),
    row(`Largest overages: ${r.inFlight} at once x ${usd(r.largestOverage, 3)}`, usd(r.inFlight * r.largestOverage), `the most one request can bill above its reservation (strong ${usd(r.overage.strong, 3)}, fast ${usd(r.overage.economical, 3)})`),
    row('Model cost at most', usd(r.worstModel)),
    row(`With the provider fee (${pct(r.upstreamFee)})`, usd(r.worstPaid), `${pct(r.worstPaid / r.leftWorst)} of what is left`),
    row('Left for the business, at least', usd(r.businessWorst)),
    '',
    `Expected month: ${u.tasks} Agent tasks and ${u.polishes} polished dictations a workday, ${u.workdays} workdays. Fast first: each task is a planning turn on the strong tier and ${u.stepsPerTask} steps on the fast tier, and one task in ${u.escalateEveryTasks} asks the strong tier once more after two failed steps; dictations use the fast tier.`,
    `  Without caching: models ${usd(r.expectedPlain.cost)} (${usd(r.expectedPaidPlain)} with the provider fee), ${pct(r.expectedPlain.strongShare)} of requests on the strong tier, ${r.expectedPlain.paced} paced. Left for the business, with a usual card: ${usd(r.businessExpectedPlain)}`,
    `  With caching:    models ${usd(r.expectedCached.cost)} (${usd(r.expectedPaidCached)} with the provider fee), ${pct(r.expectedCached.strongShare)} of requests on the strong tier, ${r.expectedCached.paced} paced. Left for the business, with a usual card: ${usd(r.businessExpectedCached)}`,
    `  Six times that work, no caching: models ${usd(r.heavyPlain.cost)} in the month, ${r.heavyPlain.paced} requests paced, none refused`,
    '',
    `What a day holds: ${usd(r.refillPerDay)} of model time, plus a ${usd(PLAN.bucket.capacityUsd)} burst`,
    `  Agent steps on the strong tier:  about ${pd.strongSteps.toFixed(1)} (about ${pd.strongStepsCached.toFixed(1)} with caching)`,
    `  Agent steps on the fast tier:    about ${pd.economicalSteps.toFixed(0)} (about ${pd.economicalStepsCached.toFixed(0)} with caching)`,
    `  Polished dictations:             about ${pd.polishes.toFixed(0)}`,
    `  Heavy use means more than about ${copy.economicalSteps} Agent steps a day, day after day; a busy day of ${copy.workdayTasks} Agent tasks is about ${copy.workdaySteps} steps.`,
    '',
    'When the allowance is used up (every step on the fast tier, paced), by request size',
    `  ${'size'.padEnd(12)}${'text'.padStart(10)}${'each step'.padStart(12)}${'cached'.padStart(10)}${'first step'.padStart(13)}`,
    ...r.table.map((t) => `  ${t.name.padEnd(12)}${`${(t.textBytes / 1000).toFixed(1)} KB`.padStart(10)}${`${t.stepMinutes.toFixed(1)} min`.padStart(12)}${`${t.stepCachedMinutes.toFixed(1)} min`.padStart(10)}${`${t.firstStepMinutes.toFixed(1)} min`.padStart(13)}`),
    `  Each polished dictation waits about ${w.polishSeconds.toFixed(0)} seconds.`,
    `  The largest accepted request (${(r.worst.shape.textBytes / 1000).toFixed(0)} KB of text, ${r.worst.shape.images} images${r.worst.shape.oneHourCache ? ', 1-hour cache price' : ''}): its first step waits up to ${w.firstStepMinutes.toFixed(1)} minutes, per step.`,
    `  The longest wait at all: paying back ${r.inFlight} largest overages plus that first step, ${w.overageHours.toFixed(1)} hours.`,
    '',
    `Copy numbers: ${Object.entries(copy).map(([k, v]) => `${k}=${v}`).join(', ')}`,
    '  The plan text uses the figures without caching: they hold even when a cache misses.',
    ...problems.map((p) => `  COPY: ${p}`),
    '',
    `In one line: ${doc.oneLine.replaceAll('**', '')}`,
    '',
    ...checks.map(([what, ok]) => `${ok ? 'PASS' : 'FAIL'}  ${what}`),
  ];
  console.log(lines.join('\n'));
}

if (args.includes('--check') && checks.some(([, ok]) => !ok)) process.exit(1);
