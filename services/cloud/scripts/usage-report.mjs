#!/usr/bin/env node
// The owner's figures from the service's storage: counts and dollars only,
// no account ids and no content. Overage is model cost a provider billed above
// a request's reservation (docs/pricing.md, "The bound"); a rising overage
// means the price snapshot needs refreshing. With the remote store it runs on
// the owner's token, which may run only the owner's ops (totals among them).
//   node --env-file=.env.cloud-test services/cloud/scripts/usage-report.mjs

import { fileURLToPath } from 'node:url';
import { loadConfig } from '../src/config.mjs';
import { NOT_ALLOWED, openStore } from '../src/store.mjs';

/** The report's lines from `store`, and an exit code: 0 done, 2 the token may not, 1 the store did not answer. */
export async function reportLines(store) {
  let t;
  try {
    t = await store.totals();
  } catch (error) {
    if (error?.status === 403) return { code: 2, lines: [NOT_ALLOWED] };
    return { code: 1, lines: [`The store did not answer (${error?.op ? `${error.op}, ${error.status || 'no answer'}` : 'error'}). Run the command again.`] };
  }
  const usd = (n) => `$${n.toFixed(4)}`;
  return {
    code: 0,
    lines: [
      `Accounts with usage:      ${t.accounts}`,
      `Premium accounts now:     ${t.premiumAccounts}`,
      `Accounts with a grant:    ${t.grantedAccounts}`,
      `Requests:                 ${t.requests}`,
      `Paced requests:           ${t.paced}`,
      `Model cost charged:       ${usd(t.costUsd)}`,
      `Overage above reservations: ${usd(t.overageUsd)}`,
    ],
  };
}

async function main() {
  // The same store the service uses: the remote store with its three settings, else the SQLite file.
  const store = await openStore(loadConfig());
  try {
    const { code, lines } = await reportLines(store);
    for (const line of lines) (code ? console.error : console.log)(line);
    process.exitCode = code;
  } finally {
    await store.close();
  }
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) await main();
