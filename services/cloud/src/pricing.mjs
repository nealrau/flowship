// The Premium pricing calculation, from the dated price snapshot. Used by
// scripts/pricing.mjs (check 8.4) and by the copy test, so the numbers the
// site, the app and docs/pricing.md show cannot drift from the calculation.

import { readFileSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { PLAN } from './plan.mjs';
import { PROVIDERS, loadConfig } from './config.mjs';
import { feeOf } from './providers.mjs';
import { Pacer, bucketRules, memoryStore } from './bucket.mjs';
import { cachesPrompts, costOf, loadSnapshot, overageCeiling, pricesFor, reservationFor, worstReservation } from './meter.mjs';

const here = dirname(fileURLToPath(import.meta.url));
export const REPO = join(here, '..', '..', '..');
const DAY = 86_400_000;

// Token shapes of Flow's requests (estimates; see docs/pricing.md).
export const SHAPES = {
  polish: { stable: 900, fresh: 150, output: 120 }, // Scribe smart mode: rules + one dictation
  step: { stable: 3000, screenshot: 1600, perStep: 400, output: 300 }, // one Agent step with a screenshot
};

function stepCounts(k, caching) {
  const { stable, screenshot, perStep, output } = SHAPES.step;
  const prompt = stable + screenshot + perStep * k;
  if (!caching) return { prompt, cached: 0, written: 0, completion: output, reported: null };
  const cached = k === 0 ? 0 : stable + screenshot + perStep * (k - 1);
  return { prompt, cached, written: prompt - cached, completion: output, reported: null };
}

function polishCounts(warm, caching) {
  const { stable, fresh, output } = SHAPES.polish;
  const prompt = stable + fresh;
  if (!caching) return { prompt, cached: 0, written: 0, completion: output, reported: null };
  return warm ? { prompt, cached: stable, written: 0, completion: output, reported: null } : { prompt, cached: 0, written: stable, completion: output, reported: null };
}

/** Bytes of request JSON per token the service's estimate uses (config premium.bytesPerToken). */
let BPT = 2.5;
/** The size the service measures for such a request, when its estimate is right. */
const sizeOf = (counts, images) => ({ textBytes: Math.round(BPT * (counts.prompt - images * SHAPES.step.screenshot)), images, oneHourCache: false });

/**
 * An Agent step with one screenshot whose text is `textBytes` long, billed as
 * the estimate expects: without caching, or with everything but the newest
 * 2,000 tokens read from the cache.
 */
function stepOfSize(textBytes, caching) {
  const prompt = Math.ceil(textBytes / BPT) + SHAPES.step.screenshot;
  const output = SHAPES.step.output;
  if (!caching) return { prompt, cached: 0, written: 0, completion: output, reported: null };
  const written = Math.min(prompt, 2000);
  return { prompt, cached: prompt - written, written, completion: output, reported: null };
}

/** "about" numbers as the copy writes them: whole below 100, then tens, then hundreds, with commas. */
export function about(n) {
  const v = n < 100 ? Math.floor(n) : n < 1000 ? Math.floor(n / 10) * 10 : Math.floor(n / 100) * 100;
  return v.toLocaleString('en-US');
}
/** Minutes as the copy writes them: whole minutes, fives from ten up. */
export const minutes = (m) => String(m < 10 ? Math.max(1, Math.round(m)) : Math.round(m / 5) * 5);
/** An upper bound in minutes, rounded up to fives (never understated). */
export const upToMinutes = (m) => String(Math.ceil(m / 5) * 5);
/** An upper bound in hours, rounded up (never understated). */
export const upToHours = (h) => String(Math.ceil(h));
/** Seconds as the copy writes them: fives. */
export const seconds = (s) => String(Math.max(5, Math.round(s / 5) * 5));

export function calculate() {
  const snapshot = loadSnapshot(join(here, '..', 'pricing'));
  const config = loadConfig({});
  BPT = config.premium.bytesPerToken;
  // Every provider Premium can run on. The promises use the most expensive model of each tier among them, so
  // they hold whichever providers are set and whichever one serves.
  const tierOn = (i) => PROVIDERS.map((p) => config.providers[p].models[i]);
  const strongAll = tierOn(0);
  const fastAll = tierOn(1);
  const maxOver = (list, fn) => Math.max(...list.map(fn));
  /** A tier's reservation and cost at its most expensive model. */
  const reserveOn = (list, size) => maxOver(list, (m) => reservationFor(snapshot, m, size, config.premium).usd);
  const costOn = (list, counts) => maxOver(list, (m) => costOf(snapshot, m, counts));
  const [strong, economical] = [strongAll.join(' or '), fastAll.join(' or ')];
  const models = [...strongAll, ...fastAll];

  // Money in: the price, less every payment fee. The card fee at its highest (a foreign card in
  // another currency), and Stripe's 3.5 percent for Managed Payments, counted whether it is on or off.
  // Both may be taken on the total with tax, so both are counted on the price with the highest tax
  // rate assumed (the tax itself is not FlowShip's money).
  const price = PLAN.priceUsd;
  const charged = price * (1 + PLAN.highestTaxRate);
  const s = snapshot.stripe;
  const stripeWorst = charged * (s.cardPercent + s.internationalCardPercent + s.currencyConversionPercent + s.billingPercent) + s.cardFixedUsd;
  const stripeExpected = charged * (s.cardPercent + s.billingPercent) + s.cardFixedUsd;
  const managedPayments = charged * PLAN.managedPaymentsPercent;
  const feesWorst = stripeWorst + managedPayments;
  const feesExpected = stripeExpected + managedPayments;
  const leftWorst = price - feesWorst;
  const leftExpected = price - feesExpected;
  // The profit rule: models cost at most this much, with the provider's fee; the rest is the margin.
  const modelCap = PLAN.modelShareMax * leftWorst;
  // The highest provider fee (OpenRouter's credit fee), counted on every request whichever provider serves.
  const upstreamFee = Math.max(...PROVIDERS.map((p) => feeOf(snapshot, p)));

  const rules = bucketRules(PLAN.bucket);
  const refillPerDay = PLAN.bucket.refillUsdPerMonth / PLAN.bucket.monthDays;
  const refillPerMinute = refillPerDay / 1440;
  // The largest overage one request can have (its size limits make this finite),
  // and how many can be running at once on one account.
  const overage = {
    strong: maxOver(strongAll, (m) => overageCeiling(snapshot, m, config.premium.strongMaxTextBytes, config.premium)),
    economical: maxOver(fastAll, (m) => overageCeiling(snapshot, m, config.premium.maxTextBytes, config.premium)),
  };
  const largestOverage = Math.max(overage.strong, overage.economical);
  const inFlight = config.premium.maxInFlight;
  // Each $12 can buy a month and, when the renewal fails, the grace days after it (buying again is
  // refused while that renewal is unpaid, but a new account can buy): their refill counts too.
  const graceRefill = refillPerDay * PLAN.pastDueGraceDays;
  const worstModel = PLAN.bucket.capacityUsd + PLAN.bucket.refillUsdPerMonth + graceRefill + inFlight * largestOverage;
  const worstPaid = worstModel * (1 + upstreamFee);
  // What the business keeps in the worst case (any user, the highest fees).
  const businessWorst = leftWorst - worstPaid;

  const perRequest = {};
  for (const [name, list] of [[strong, strongAll], [economical, fastAll]]) {
    perRequest[name] = {
      stepPlain: costOn(list, stepCounts(3, false)),
      stepCached: costOn(list, stepCounts(3, true)),
      polishPlain: costOn(list, polishCounts(false, false)),
      polishCached: costOn(list, polishCounts(true, true)),
      stepReservation: reserveOn(list, sizeOf(stepCounts(3, false), 1)),
    };
  }

  /**
   * A month of a usual Premium user through the real bucket, fast first (PLAN.usualDay): on each of
   * 22 workdays, 10 Agent tasks, each a planning turn that asks for the strong tier and 6 steps on
   * the fast tier, one task in 4 with an escalation to the strong tier after two failed steps (after
   * its third step), and 40 dictations polished on the fast tier, at random times between 9:00 and
   * 18:00. As the service does: the strong tier serves only when the bucket can pay for it now,
   * otherwise the fast one; a request waits only when even the fast tier cannot be paid.
   */
  function simulate({ caching, tasksPerDay = PLAN.usualDay.tasks, stepsPerTask = PLAN.usualDay.stepsPerTask, polishesPerDay = PLAN.usualDay.polishes, escalateEvery = PLAN.usualDay.escalateEveryTasks, seed = 7 }) {
    let t = 0;
    const pacer = new Pacer(rules, memoryStore(), () => t);
    let x = seed;
    const random = () => ((x = (x * 1664525 + 1013904223) >>> 0) / 2 ** 32);
    const events = [];
    for (let day = 0, workdays = 0; day < 31 && workdays < PLAN.usualDay.workdays; day++) {
      if (day % 7 === 5 || day % 7 === 6) continue;
      workdays += 1;
      const open = day * DAY + 9 * 3_600_000;
      for (let i = 0; i < tasksPerDay; i++) events.push({ at: open + random() * 9 * 3_600_000, kind: 'task' });
      for (let i = 0; i < polishesPerDay; i++) events.push({ at: open + random() * 9 * 3_600_000, kind: 'polish' });
    }
    events.sort((a, b) => a.at - b.at);
    const tally = { cost: 0, requests: 0, strong: 0, askedStrong: 0, paced: 0, waitedMs: 0 };
    let lastPolish = -Infinity;
    const fast = 1;
    const run = (counts, images, wantStrong) => {
      const size = sizeOf(counts, images);
      let tier = fast;
      let r = null;
      if (wantStrong) {
        tally.askedStrong += 1;
        const strongCost = size.textBytes <= config.premium.strongMaxTextBytes ? reserveOn(strongAll, size) : Infinity;
        if (strongCost <= rules.capacity) {
          r = pacer.reserve('u', strongCost);
          if (r.ok) tier = 0;
        }
      }
      if (tier !== 0) {
        const fastCost = reserveOn(fastAll, size);
        r = pacer.reserve('u', fastCost);
        if (!r.ok) {
          tally.paced += 1;
          tally.waitedMs += r.waitMs;
          t += r.waitMs;
          r = pacer.reserve('u', fastCost);
          if (!r.ok) {
            t += r.waitMs;
            r = pacer.reserve('u', fastCost);
          }
        }
      }
      const actual = costOn(tier === 0 ? strongAll : fastAll, counts);
      pacer.settle('u', r.id, actual);
      tally.cost += actual;
      tally.requests += 1;
      if (tier === 0) tally.strong += 1;
    };
    let task = 0;
    const monthEnd = PLAN.bucket.monthDays * DAY;
    for (const e of events) {
      // One month of time: work that waiting pushed past it is not part of this month.
      if (Math.max(t, e.at) >= monthEnd) break;
      t = Math.max(t, e.at);
      if (e.kind === 'polish') {
        const warm = t - lastPolish < 5 * 60_000;
        lastPolish = t;
        run(polishCounts(warm, caching), 0, false);
      } else {
        task += 1;
        run(stepCounts(0, caching), 1, true); // the planning turn
        t += 20_000;
        for (let k = 1; k <= stepsPerTask; k++) {
          run(stepCounts(k, caching), 1, false);
          t += 20_000;
          // Two failed steps: one escalation to the strong tier, in one task of `escalateEvery`.
          if (k === 3 && task % escalateEvery === 0) {
            run(stepCounts(k, caching), 1, true);
            t += 20_000;
          }
        }
      }
    }
    return { ...tally, strongShare: tally.strong / tally.requests, askedStrongShare: tally.askedStrong / tally.requests };
  }

  const expectedPlain = simulate({ caching: false });
  const expectedCached = simulate({ caching: true });
  const heavyPlain = simulate({ caching: false, tasksPerDay: 60, polishesPerDay: 200 });
  // A usual workday in requests: per task a planning turn, its steps, and the share of an escalation.
  const usual = PLAN.usualDay;
  const workdayRequests = usual.tasks * (1 + usual.stepsPerTask + 1 / usual.escalateEveryTasks);

  const e = perRequest[economical];
  const st = perRequest[strong];
  const perDay = {
    strongSteps: refillPerDay / st.stepPlain,
    strongStepsCached: refillPerDay / st.stepCached,
    economicalSteps: refillPerDay / e.stepPlain,
    economicalStepsCached: refillPerDay / e.stepCached,
    polishes: refillPerDay / e.polishPlain,
  };
  // Once the bucket is empty Flow uses the economical model. Each step then
  // waits for the refill to cover what the step before it cost; the first step
  // after the bucket runs dry waits until it covers that step's whole
  // reservation, which grows with the size of the request.
  const typicalBytes = Math.round(BPT * (stepCounts(3, false).prompt - SHAPES.step.screenshot));
  const SIZES = [
    { name: 'short', textBytes: 4000 },
    { name: 'typical', textBytes: typicalBytes },
    { name: 'long', textBytes: 60_000 },
    { name: 'size limit', textBytes: config.premium.maxTextBytes },
  ];
  const table = SIZES.map(({ name, textBytes }) => {
    const size = { textBytes, images: 1, oneHourCache: false };
    return {
      name,
      textBytes,
      stepMinutes: costOn(fastAll, stepOfSize(textBytes, false)) / refillPerMinute,
      stepCachedMinutes: costOn(fastAll, stepOfSize(textBytes, true)) / refillPerMinute,
      firstStepMinutes: reserveOn(fastAll, size) / refillPerMinute,
    };
  });
  const row = (n) => table.find((t) => t.name === n);
  // The largest reservation on the fast tier, at its most expensive model.
  const worst = fastAll.map((m) => worstReservation(snapshot, m, config.premium)).reduce((a, b) => (b.usd > a.usd ? b : a));
  const waits = {
    stepMinutes: row('typical').stepMinutes,
    stepCachedMinutes: row('typical').stepCachedMinutes,
    stepLimitMinutes: row('size limit').stepMinutes,
    polishSeconds: (e.polishPlain / refillPerMinute) * 60,
    // The longest wait in normal use: the first step after the allowance runs out, at the size limit.
    // The longest wait in normal use: the first step after the allowance runs out, for the largest
    // request the service accepts (text at the limit, every image, 1-hour cache price). From an empty
    // bucket a request always waits on the fast model: the strongest is only chosen when it fits now.
    firstStepMinutes: worst.usd / refillPerMinute,
    strongStepMinutes: st.stepPlain / refillPerMinute,
    // The longest wait at all: paying back the largest overages of the requests that can run at once.
    overageHours: (inFlight * largestOverage + worst.usd) / refillPerMinute / 60,
  };
  const copy = {
    price: `$${price}`,
    strongSteps: about(perDay.strongSteps),
    economicalSteps: about(perDay.economicalSteps),
    polishes: about(perDay.polishes),
    waitStep: minutes(waits.stepMinutes),
    waitStepCached: minutes(waits.stepCachedMinutes),
    waitPolish: seconds(waits.polishSeconds),
    waitStepLimit: minutes(waits.stepLimitMinutes),
    waitFirst: upToMinutes(waits.firstStepMinutes),
    waitFirstTypical: minutes(row('typical').firstStepMinutes),
    waitOverage: upToHours(waits.overageHours),
    limitKb: String(Math.round(config.premium.maxTextBytes / 1000)),
    maxImages: String(config.premium.maxImages),
    left: `$${leftWorst.toFixed(2)}`,
    modelCap: `$${modelCap.toFixed(2)}`,
    modelShare: `${Math.round(PLAN.modelShareMax * 100)} percent`,
    workdayTasks: String(usual.tasks),
    workdaySteps: about(workdayRequests),
    bucketMonth: `$${(PLAN.bucket.capacityUsd + PLAN.bucket.refillUsdPerMonth + graceRefill).toFixed(2)}`,
    graceDays: String(PLAN.pastDueGraceDays),
    charged: `$${charged.toFixed(2)}`,
    taxPercent: String(Math.round(PLAN.highestTaxRate * 100)),
    overagePart: `$${(inFlight * largestOverage).toFixed(2)}`,
    worst: `$${worstModel.toFixed(2)}`,
    worstPaid: `$${worstPaid.toFixed(2)}`,
  };

  // What the business keeps in the expected month (the usual card fee), with and without caching.
  const expectedPaidPlain = expectedPlain.cost * (1 + upstreamFee);
  const expectedPaidCached = expectedCached.cost * (1 + upstreamFee);
  const businessExpectedPlain = leftExpected - expectedPaidPlain;
  const businessExpectedCached = leftExpected - expectedPaidCached;

  const checks = [
    ['The price is below $20 a month', price < 20],
    [
      `Profit rule: the most one subscriber can cost in models for each month paid (burst + refill + the refill of the grace days after a failed renewal + the largest overages, with the provider fee) is at most ${Math.round(PLAN.modelShareMax * 100)} percent of what is left after the highest card fee and Managed Payments, both on the price with the highest tax`,
      worstPaid <= modelCap + 1e-9,
    ],
    ['The expected month without caching leaves money for the business', businessExpectedPlain > 0 && expectedPaidPlain <= modelCap],
    ['The expected month with caching leaves money for the business', businessExpectedCached > 0 && expectedPaidCached <= modelCap],
    ['A usual month is never paced (fast first)', expectedPlain.paced === 0 && expectedCached.paced === 0],
    ['A heavy month never costs more than the worst case', heavyPlain.cost <= worstModel],
    ['Every Premium model caches prompts', models.every((m) => cachesPrompts(snapshot, m))],
    // Keeps ordinary tasks quick: no accepted request is reserved at the long-prompt price.
    ['The largest accepted request stays below the fast model\u2019s long-prompt price, on every provider', fastAll.every((m) => pricesFor(snapshot, m, worst.inputTokens).input === pricesFor(snapshot, m, 0).input)],
    // OpenAI's tiers were chosen at or below Claude's prices, so no tier costs more on OpenAI.
    ['No OpenAI model costs more than the Claude model of its tier', [0, 1].every((i) => ['input', 'output', 'cacheRead', 'cacheWrite'].every((k) => pricesFor(snapshot, config.providers.openai.models[i])[k] <= pricesFor(snapshot, config.providers.anthropic.models[i])[k]))],
    ['The service runs with the plan’s bucket', config.bucket.capacityUsd === PLAN.bucket.capacityUsd && config.bucket.refillUsdPerMonth === PLAN.bucket.refillUsdPerMonth && config.bucket.monthDays === PLAN.bucket.monthDays],
  ];

  return {
    snapshot,
    strong,
    economical,
    price,
    charged,
    graceRefill,
    stripeWorst,
    stripeExpected,
    managedPayments,
    feesWorst,
    feesExpected,
    leftWorst,
    leftExpected,
    modelCap,
    businessWorst,
    expectedPaidPlain,
    expectedPaidCached,
    businessExpectedPlain,
    businessExpectedCached,
    workdayRequests,
    upstreamFee,
    refillPerDay,
    worstModel,
    worstPaid,
    expectedPlain,
    expectedCached,
    heavyPlain,
    perRequest,
    perDay,
    waits,
    table,
    worst,
    overage,
    largestOverage,
    inFlight,
    copy,
    checks,
  };
}

const NUMBER_WORDS = ['no', 'one', 'two', 'three', 'four', 'five', 'six'];
const usd = (n, digits = 2) => `$${n.toFixed(digits)}`;
const pct = (n) => `${Number((n * 100).toFixed(1))}%`;

/**
 * The lines docs/pricing.md must hold, word for word: the money table, the
 * worst case, the expected month and the one-line summary. The copy check
 * looks for each; `pricing.mjs --doc` prints them.
 */
export function docLines(r) {
  const s = r.snapshot.stripe;
  const share = `${Math.round(PLAN.modelShareMax * 100)} percent`;
  const expected = (label, sim, paid, left) =>
    `| ${label} | ${usd(sim.cost)} | ${usd(paid)} | ${Math.round(sim.strongShare * 100)}% | ${sim.paced ? sim.paced : 'none'} | ${usd(left)} |`;
  return {
    money: [
      `| Price | ${usd(r.price)} |`,
      `| Card fee, highest case (${pct(s.cardPercent)} + ${pct(s.internationalCardPercent)} foreign card + ${pct(s.currencyConversionPercent)} currency conversion + ${pct(s.billingPercent)} Billing, of ${usd(r.charged)}, + ${usd(s.cardFixedUsd)}) | -${usd(r.stripeWorst)} |`,
      `| Managed Payments, ${pct(PLAN.managedPaymentsPercent)} of ${usd(r.charged)} (counted whether it is on or off) | -${usd(r.managedPayments)} |`,
      `| Left after the payment fees | ${usd(r.leftWorst)} |`,
      `| At most ${share} of that for models | ${usd(r.modelCap)} |`,
    ],
    worst: [
      `| Bucket burst | ${usd(PLAN.bucket.capacityUsd)} |`,
      `| Refill, ${usd(r.refillPerDay, 3)} a day for ${PLAN.bucket.monthDays} days | ${usd(PLAN.bucket.refillUsdPerMonth)} |`,
      `| Refill of the ${PLAN.pastDueGraceDays} grace days after a failed renewal | ${usd(r.graceRefill)} |`,
      `| Largest overages: ${NUMBER_WORDS[r.inFlight] ?? r.inFlight} requests at once, ${usd(r.largestOverage, 3)} each | ${usd(r.inFlight * r.largestOverage)} |`,
      `| Model cost at most | ${usd(r.worstModel)} |`,
      `| With the provider's ${pct(r.upstreamFee)} credit fee | ${usd(r.worstPaid)} |`,
      `| Left for the business, at least | ${usd(r.businessWorst)} |`,
    ],
    expected: [
      expected('Without caching', r.expectedPlain, r.expectedPaidPlain, r.businessExpectedPlain),
      expected('With caching', r.expectedCached, r.expectedPaidCached, r.businessExpectedCached),
    ],
    oneLine: `**${usd(r.price)} - ${usd(r.stripeWorst)} card fee - ${usd(r.managedPayments)} Managed Payments = ${usd(r.leftWorst)} left; (${usd(PLAN.bucket.capacityUsd)} burst + ${usd(PLAN.bucket.refillUsdPerMonth)} refill + ${usd(r.graceRefill)} grace + ${usd(r.inFlight * r.largestOverage)} largest overages) x ${(1 + r.upstreamFee).toFixed(3)} = ${usd(r.worstPaid)}, at most ${share} of what is left (${usd(r.modelCap)}); at least ${usd(r.businessWorst)} stays with the business.**`,
    // A usual card, for the expected month; and the bound over any 31 days (no grace inside one window).
    usual: `With a usual card, ${usd(r.price)} - ${usd(r.stripeExpected)} - ${usd(r.managedPayments)} leaves ${usd(r.leftExpected)}, and the business keeps what the models do not use.`,
    bound: `What one account is charged in any ${PLAN.bucket.monthDays} days is at most **burst + refill + the largest overages of the requests that can run at once = ${usd(PLAN.bucket.capacityUsd + PLAN.bucket.refillUsdPerMonth + r.inFlight * r.largestOverage)}**, at the snapshot's prices.`,
  };
}

/** The lines of each plan card, read from the PLANS list in PlanBadge.tsx: [['free', [...]], ['premium', [...]]]. */
export function planCards(source) {
  const out = [];
  for (const m of source.matchAll(/(free|premium): \{[\s\S]*?points: \[([\s\S]*?)\]/g)) {
    out.push([m[1], [...m[2].matchAll(/'((?:[^'\\]|\\.)*)'/g)].map((x) => x[1])]);
  }
  return out;
}

/** Where the plan's words live. Each must show the calculation's numbers. */
export const COPY_FILES = {
  site: 'apps/site/src/sections/pricing.tsx',
  doc: 'docs/pricing.md',
  plans: 'packages/ui/src/PlanBadge.tsx',
  app: 'apps/desktop/src/routes/main/account/account-section.tsx',
};

/**
 * Differences between the copy and the calculation, in plain sentences.
 * Empty when the site, the doc, the plan list and the app agree with it.
 */
export function copyProblems(copy, read = (rel) => readFileSync(join(REPO, rel), 'utf8'), table = [], doc = null) {
  const problems = [];
  const text = Object.fromEntries(Object.entries(COPY_FILES).map(([k, rel]) => [k, read(rel)]));
  // The plan cards: at most three short lines each; Free leads with everything, Premium with everything in Free.
  for (const [plan, lines] of planCards(text.plans)) {
    if (lines.length > 3) problems.push(`${COPY_FILES.plans}: the ${plan} card has ${lines.length} lines; at most 3.`);
    for (const l of lines) if (l.length > 70) problems.push(`${COPY_FILES.plans}: the ${plan} card line "${l}" is longer than 70 characters.`);
    if (plan === 'free' && !/^Everything in FlowShip/.test(lines[0] ?? '')) problems.push(`${COPY_FILES.plans}: the Free card must start by saying everything in FlowShip is in it.`);
    if (plan === 'premium' && lines[0] !== 'Everything in Free.') problems.push(`${COPY_FILES.plans}: the Premium card must start with "Everything in Free."`);
  }
  // The doc's wait table, row by row, at one decimal.
  for (const t of table) {
    const label = `${t.name[0].toUpperCase()}${t.name.slice(1)}, ${String(Number((t.textBytes / 1000).toFixed(1)))} KB`;
    const line = `| ${label} | ${t.stepMinutes.toFixed(1)} min | ${t.stepCachedMinutes.toFixed(1)} min | ${t.firstStepMinutes.toFixed(1)} min |`;
    if (!text.doc.includes(line)) problems.push(`${COPY_FILES.doc} wait table: expected the row "${line}".`);
  }
  // The doc's money tables and its one-line summary, word for word (docLines).
  if (doc) for (const line of [...doc.money, ...doc.worst, ...doc.expected, doc.oneLine, doc.usual, doc.bound]) if (!text.doc.includes(line)) problems.push(`${COPY_FILES.doc}: expected the line "${line}".`);
  // Every figure, at every place it appears on the site, in the doc and in the app: [before, value, after].
  // The site and the doc must say each one at least once; no occurrence anywhere may differ.
  const figures = [
    ['about ', copy.strongSteps, ' Agent steps on the strongest model'],
    ['about ', copy.economicalSteps, ' on the fast one'],
    ['about ', copy.polishes, ' dictations'],
    ['about ', copy.waitStep, ' minutes per Agent step'],
    ['about ', copy.waitStepLimit, ' minutes per step for the largest requests'],
    ['up to about ', copy.waitFirst, ' minutes per step'],
    ['about ', copy.waitFirstTypical, ' minutes for a usual one'],
    ['up to about ', copy.waitOverage, ' hours'],
    ['', copy.limitKb, ' KB of text'],
    ['', copy.maxImages, ' images'],
    ['', copy.left, ' is left'],
    ['at most ', copy.bucketMonth, ' of model time'],
    ['counting the ', copy.graceDays, ' days Premium stays after a failed renewal'],
    ['both counted on ', copy.charged, ', the price with'],
    ['the highest tax rate assumed (', copy.taxPercent, ' percent'],
    ['at most ', copy.overagePart, ' for requests that cost more than their estimate'],
    ['', copy.worst, ', or '],
    [', or ', copy.worstPaid, ' with the provider'],
    ['', copy.price, ' a month'],
    ['at most ', String(Math.round(PLAN.modelShareMax * 100)), ' percent of what is left'],
    // What heavy use means, in numbers a person understands.
    ['more than about ', copy.economicalSteps, ' Agent steps a day'],
    ['a busy day of ', copy.workdayTasks, ' Agent tasks'],
    ['Agent tasks is about ', copy.workdaySteps, ' steps'],
  ];
  const esc = (t) => t.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  for (const where of ['site', 'doc', 'app']) {
    const flat = text[where].replace(/\s+/g, ' ');
    for (const [before, value, after] of figures) {
      const found = [...flat.matchAll(new RegExp(`${esc(before)}([$\\d][$\\d.,]*)${esc(after)}`, 'g'))].map((m) => m[1]);
      for (const v of found) if (v !== value) problems.push(`${COPY_FILES[where]} says "${before}${v}${after}"; the calculation gives ${value}.`);
      if (where !== 'app' && !found.includes(value)) problems.push(`${COPY_FILES[where]} does not say "${before}${value}${after}".`);
    }
    // Claims the size limit makes untrue.
    for (const m of flat.matchAll(/no task is cut off|never stops a task|never cuts? a task off|never cut off/gi)) problems.push(`${COPY_FILES[where]} says "${m[0]}", but a step above the size limit is refused; say the limit instead.`);
  }
  // The doc's plan lists are the cards, word for word (one source: PLANS).
  for (const [, lines] of planCards(text.plans)) for (const l of lines) if (!text.doc.includes(`- ${l}`)) problems.push(`${COPY_FILES.doc} does not list the card line "${l}".`);
  for (const [where, body] of Object.entries(text)) {
    const flat = body.replace(/\s+/g, ' ');
    if (/usually seconds/i.test(flat)) problems.push(`${COPY_FILES[where]} still says waits are "usually seconds".`);
    // Every wait the copy names must be one the calculation gives: no figure may be left over from an earlier calculation.
    const allowedMinutes = new Set([copy.waitStep, copy.waitStepCached, copy.waitStepLimit, copy.waitFirst, copy.waitFirstTypical]);
    for (const m of flat.matchAll(/(?:about|up to about) (\d+) minutes?/g)) if (!allowedMinutes.has(m[1])) problems.push(`${COPY_FILES[where]} names a wait of ${m[1]} minutes, which the calculation does not give.`);
    // The longest first wait is per step: steps waiting at the same time go one after another.
    for (const m of flat.matchAll(/up to about (\d+) minutes?( per step)?/g)) if (m[1] === copy.waitFirst && !m[2]) problems.push(`${COPY_FILES[where]} says "up to about ${m[1]} minutes" without "per step"; steps that wait at the same time each add their own wait.`);
    for (const m of flat.matchAll(/(?:about|up to about) (\d+) seconds?/g)) if (m[1] !== copy.waitPolish) problems.push(`${COPY_FILES[where]} names a wait of ${m[1]} seconds, which the calculation does not give.`);
    for (const m of flat.matchAll(/(?:about|up to about) (\d+) hours?/g)) if (m[1] !== copy.waitOverage) problems.push(`${COPY_FILES[where]} names a wait of ${m[1]} hours, which the calculation does not give.`);
    // "Unlimited" never stands alone: "paced after heavy use" sits right beside it.
    for (const m of flat.matchAll(/unlimited/gi)) {
      const near = flat.slice(m.index, m.index + 40);
      if (!/paced after heavy use/i.test(near)) problems.push(`${COPY_FILES[where]}: "${near}..." needs "paced after heavy use" beside "Unlimited".`);
    }
  }
  return problems;
}
