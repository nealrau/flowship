#!/usr/bin/env node
// Gives an account Premium without Stripe, takes it back, or lists who has it.
// It uses the same storage as the service: the remote store when
// SUPABASE_URL, SUPABASE_PUBLISHABLE_KEY and FLOWSHIP_DB_TOKEN are set (from
// the owner's Mac; Vercel has no shell), otherwise the SQLite file.
//   node --env-file=.env.cloud-test services/cloud/scripts/grant.mjs --account acct_... --note "Owner account"
//   node services/cloud/scripts/grant.mjs --revoke --account acct_...
//   node services/cloud/scripts/grant.mjs --list
// (in the image: node scripts/grant.mjs ...)
//
// The account number is shown to its owner on the site (Pricing, after Sign
// in with Google) and in the app (Settings, Account and plan): the service
// keeps no email or name, so a grant is by that number. The note says why,
// never who: no name or email. A grant never touches Stripe. Revoking it ends
// Premium at once, unless the account has a paid plan that is active. It says
// which store it used, never the token.

import { fileURLToPath } from 'node:url';
import { DEFAULT_DATABASE_PATH, remoteStorage, storageRefusal } from '../src/config.mjs';
import { NOT_ALLOWED, openStore } from '../src/store.mjs';
import { paidPlanActive } from '../src/plan.mjs';

const USAGE = 'Use: grant.mjs --account <acct_...> --note "<why>" | --revoke --account <acct_...> | --list';

/** The account number's shape (app.mjs makes it: acct_ and 32 lowercase hex characters). */
export const ACCOUNT_ID = /^acct_[0-9a-f]{32}$/;

/** Reads the arguments. Returns { action, account, note } or { problem }. */
export function parseArgs(argv) {
  const out = { action: 'grant', account: '', note: '' };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === '--list') out.action = 'list';
    else if (a === '--revoke') out.action = 'revoke';
    else if (a === '--account') out.account = String(argv[++i] ?? '').trim();
    else if (a === '--note') out.note = String(argv[++i] ?? '').trim();
    else return { problem: `Unknown argument ${a}. ${USAGE}` };
  }
  if (out.action === 'list') return out;
  if (!ACCOUNT_ID.test(out.account)) return { problem: `--account needs an account number (acct_ followed by 32 letters and digits). ${USAGE}` };
  if (out.action === 'grant' && !out.note) return { problem: `--note needs a few words on why (never a name or an email). ${USAGE}` };
  if (out.note.length > 200) return { problem: '--note is longer than 200 characters.' };
  return out;
}

/**
 * Runs one action on `store` (store.mjs) and returns { code, lines }: 0 done,
 * 2 nothing done (a wrong argument or an unknown account). `now` is the clock (ms).
 */
export async function runGrant(store, argv, now = Date.now()) {
  try {
    return await grantSteps(store, argv, now);
  } catch (error) {
    // The door refused the op for this token's role: say so plainly (the owner's token runs only the owner's ops).
    if (error?.status === 403) return { code: 2, lines: [NOT_ALLOWED] };
    throw error;
  }
}

async function grantSteps(store, argv, now) {
  const args = parseArgs(argv);
  if (args.problem) return { code: 2, lines: [args.problem] };
  if (args.action === 'list') {
    const rows = await store.allGrants();
    if (!rows.length) return { code: 0, lines: ['No account has Premium by grant.'] };
    return { code: 0, lines: rows.map((g) => `${g.account_id}  since ${new Date(Number(g.created_at)).toISOString().slice(0, 10)}  ${g.note ?? ''}`.trimEnd()) };
  }
  const account = await store.accountById(args.account);
  if (!account) return { code: 2, lines: [`No account ${args.account} in this store. Its owner finds the number on the site (Pricing, after signing in) or in the app (Settings, Account and plan).`] };
  if (args.action === 'revoke') {
    if (!(await store.removeGrant(args.account))) return { code: 2, lines: [`${args.account} has no grant.`] };
    // The service's own test: a plan past due beyond the grace no longer keeps Premium.
    return { code: 0, lines: [`Revoked the grant of ${args.account}. ${paidPlanActive(account, now) ? 'Premium stays while its paid plan lasts.' : 'Premium has ended for it.'}`] };
  }
  await store.putGrant(args.account, args.note, now);
  return { code: 0, lines: [`${args.account} has Premium by grant from now on (${args.note}). Nothing was sent to Stripe.`] };
}

/** Which store the settings choose, in words (an address's host, never the token). */
export function storeLabel(env) {
  const remote = remoteStorage(env);
  return remote ? `the remote store at ${new URL(remote.url).host}` : `the SQLite file ${env.DATABASE_PATH || DEFAULT_DATABASE_PATH}`;
}

async function main() {
  const env = process.env;
  const refusal = storageRefusal(env);
  if (refusal) {
    console.error(refusal);
    process.exitCode = 2;
    return;
  }
  const store = await openStore({ storage: { remote: remoteStorage(env) }, databasePath: env.DATABASE_PATH || DEFAULT_DATABASE_PATH });
  try {
    const { code, lines } = await runGrant(store, process.argv.slice(2));
    for (const line of lines) (code ? console.error : console.log)(line);
    console.log(`Store: ${storeLabel(env)}.`);
    process.exitCode = code;
  } catch (error) {
    console.error(`The store did not answer (${error?.op ? `${error.op}, ${error.status || 'no answer'}` : 'error'}). Run the command again; --list shows what is set.`);
    process.exitCode = 1;
  } finally {
    await store.close();
  }
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) await main();
