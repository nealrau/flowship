// The Premium plan in numbers. docs/pricing.md explains each one, and
// scripts/pricing.mjs --check proves the price pays for the model usage.

export const PLAN = {
  name: 'Premium',
  // US dollars a month, tax added on top where it applies.
  priceUsd: 12,
  interval: 'month',
  // Stripe's Managed Payments fee, on top of the card fee. Counted always, so
  // the calculation holds whether Managed Payments is on or off.
  managedPaymentsPercent: 0.035,
  // The card and Managed Payments fees may be taken on the total with tax, so
  // both are counted on the price plus the highest tax rate assumed: 27 percent,
  // Hungary's standard VAT rate, the highest standard VAT rate in the European
  // Union (docs/pricing.md names the source).
  highestTaxRate: 0.27,
  // The profit rule (lead decision L29): the most one subscriber can cost in
  // models for each month paid (burst, a month's refill, the refill of the
  // grace days after a failed renewal, and the largest overages, with the
  // provider's fee) is at most this share of what is left after the payment
  // fees. The rest is the margin.
  modelShareMax: 0.6,
  // The pace bucket. The refill was $7.75 before L29 and $4.50 before the grace
  // was counted; $4.00 keeps the worst case within 60 percent of what is left
  // (pricing.mjs).
  bucket: { capacityUsd: 1, refillUsdPerMonth: 4, monthDays: 31 },
  // The usual day the calculation assumes (fast first, docs/pricing.md): 10
  // Agent tasks, each one planning turn on the strong tier and 6 steps on the
  // fast tier, one task in 4 with an escalation to the strong tier after two
  // failed steps, and 40 dictations polished by Flow on the fast tier.
  usualDay: { tasks: 10, stepsPerTask: 6, escalateEveryTasks: 4, polishes: 40, workdays: 22 },
  // Premium ends when a renewal has been unpaid (past_due) this many days after
  // it failed, whatever the dashboard's retry settings, and comes back the
  // moment the invoice is paid (Stripe keeps retrying for up to 2 weeks). Each
  // grace day is allowance on top of the month paid, so the profit rule counts
  // it: 3 days is the most the rule allows with the $4.00 refill (15 days had
  // given 46 days of allowance per $12).
  pastDueGraceDays: 3,
};

/**
 * True while an account's paid plan keeps Premium at `now` (ms): the stored
 * plan is on, and a renewal is not past due for longer than the grace. The one
 * test the service (app.mjs) and scripts/grant.mjs both use.
 */
export function paidPlanActive(account, now) {
  if (!account?.premium) return false;
  const pastDueTooLong = account.subscription_status === 'past_due' && account.past_due_since != null && now - Number(account.past_due_since) > PLAN.pastDueGraceDays * 86_400_000;
  return !pastDueTooLong;
}
