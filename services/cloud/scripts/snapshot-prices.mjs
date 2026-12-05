#!/usr/bin/env node
// Saves a dated snapshot of the published model prices the Premium plan uses,
// so the pricing check (pricing.mjs --check) and the service's metering run
// offline from a file in the repository.
//   node services/cloud/scripts/snapshot-prices.mjs
// Source: https://openrouter.ai/api/v1/models (prices equal the providers' own,
// no markup on inference; OpenRouter adds a fee on credit purchases instead).
// The Stripe fees below were read from https://stripe.com/pricing on the same
// day; they have no API, so update them by hand when Stripe changes them.

import { writeFileSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const MODELS = [
  // The Premium tiers (strongest first), then alternatives shown in docs/pricing.md.
  'anthropic/claude-sonnet-5.5',
  'anthropic/claude-haiku-5.5',
  'openai/gpt-6.2-sol',
  'openai/gpt-6.1-terra',
  'openai/gpt-6-luna',
  'google/gemini-4-hydrogen',
];

const per = (v) => (v === undefined || v === null ? null : Number((Number(v) * 1e6).toPrecision(6)));

const res = await fetch('https://openrouter.ai/api/v1/models');
if (!res.ok) {
  console.error(`Could not fetch prices (${res.status}). The saved snapshot is unchanged.`);
  process.exit(1);
}
const { data } = await res.json();
const day = new Date().toISOString().slice(0, 10);
const models = {};
for (const id of MODELS) {
  const m = data.find((x) => x.id === id);
  if (!m) {
    console.error(`Not listed any more: ${id}`);
    process.exit(1);
  }
  const p = m.pricing;
  models[id] = {
    name: m.name,
    contextTokens: m.context_length,
    vision: (m.architecture?.input_modalities ?? []).includes('image'),
    // US dollars per million tokens.
    input: per(p.prompt),
    output: per(p.completion),
    cacheRead: per(p.input_cache_read),
    cacheWrite: per(p.input_cache_write),
    cacheWrite1h: per(p.input_cache_write_1h),
    longPrompt: (p.overrides ?? []).map((o) => ({
      minPromptTokens: o.min_prompt_tokens,
      input: per(o.prompt),
      output: per(o.completion),
      cacheRead: per(o.input_cache_read),
      cacheWrite: per(o.input_cache_write),
      cacheWrite1h: per(o.input_cache_write_1h),
    })),
  };
}

const snapshot = {
  fetchedAt: day,
  sources: {
    models: 'https://openrouter.ai/api/v1/models',
    anthropic: 'https://platform.claude.com/docs/en/about-claude/pricing (Sonnet 5.5 and Haiku 5.5 rows match)',
    stripe: 'https://stripe.com/pricing',
    openrouterFee: 'https://openrouter.ai/docs/faq',
  },
  unit: 'USD per million tokens',
  models,
  stripe: {
    // Read 2026-12-04. Domestic card, plus the surcharges a foreign card can add.
    cardPercent: 0.029,
    cardFixedUsd: 0.3,
    internationalCardPercent: 0.015,
    currencyConversionPercent: 0.01,
    billingPercent: 0.007,
  },
  upstream: { name: 'OpenRouter', creditFeePercent: 0.055 },
};

const file = join(here, '..', 'pricing', `snapshot-${day}.json`);
writeFileSync(file, `${JSON.stringify(snapshot, null, 2)}\n`);
console.log(`Saved ${file}`);
