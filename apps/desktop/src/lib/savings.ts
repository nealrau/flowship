/**
 * "Money saved" for the streak (decision D76): what a paid dictation subscription would have
 * cost since the first dictation with FlowShip. The baseline is $12 a month, the yearly-billed
 * price of Wispr Flow Pro on its own pricing page (https://wisprflow.ai/pricing) in December 2026.
 * Prorated by calendar days, because a subscription costs the same whether or not you dictate.
 */

/** US dollars per month for a typical paid dictation subscription, billed yearly. */
export const SUBSCRIPTION_USD_PER_MONTH = 12;

const DAYS_PER_MONTH = 365.25 / 12;

/** One plain line for the screen, without naming another product. */
export const SAVINGS_BASIS = `What a $${SUBSCRIPTION_USD_PER_MONTH}-a-month dictation subscription would have cost since your first dictation.`;

/** Dollars saved from `since` (YYYY-MM-DD, local) to `now`, counting the first day. */
export function dollarsSaved(since: string | null, now: Date = new Date()): number {
  if (!since) return 0;
  const [y, m, d] = since.split('-').map(Number);
  const start = new Date(y ?? 1970, (m ?? 1) - 1, d ?? 1);
  const today = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  const days = Math.max(1, Math.round((today.getTime() - start.getTime()) / 86_400_000) + 1);
  return Math.round((days / DAYS_PER_MONTH) * SUBSCRIPTION_USD_PER_MONTH * 100) / 100;
}

/** "$4.73", "$120", "$1,284": cents only under $100. */
export function formatDollars(amount: number): string {
  return amount < 100
    ? amount.toLocaleString('en-US', { style: 'currency', currency: 'USD', minimumFractionDigits: 2, maximumFractionDigits: 2 })
    : amount.toLocaleString('en-US', { style: 'currency', currency: 'USD', maximumFractionDigits: 0 });
}

/** "12.4K", "1.2M": compact token counts for small spaces. */
export function compactCount(n: number): string {
  return n.toLocaleString('en-US', { notation: 'compact', maximumFractionDigits: 1 });
}
