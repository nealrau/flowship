# FlowShip cloud service

Accounts (Sign in with Google), Premium through Stripe (test mode on this Mac; live mode only on Vercel or another host with every live setting, owner steps, Going live), and the OpenAI-compatible endpoint (`/v1/chat/completions`, `/v1/models`) that Premium uses for Agent and Flow. Plain Node 22.13 or later: `node:http`, `node:crypto`, `node:sqlite` and `fetch`, no packages.

```
node --env-file-if-exists=.env services/cloud/src/server.mjs     # port 8787; says what is missing
node --test services/cloud/test/                                 # against local stand-ins for Google, Stripe and the provider
node services/cloud/scripts/pricing.mjs --check                  # the price pays for the models (docs/pricing.md)
node --env-file=.env services/cloud/scripts/stripe-test-mode.mjs # the same flow against real Stripe test mode
node --env-file-if-exists=.env services/cloud/scripts/usage-report.mjs   # counts, cost and overage
node --env-file=.env services/cloud/scripts/forward-events.mjs  # local stand-in for `stripe listen` (test mode, this Mac only)
STRIPE_LIVE=yes node services/cloud/scripts/stripe-live-setup.mjs --secret-file <new file>  # live mode (inside scripts/go-live.sh): product, price, portal, webhook endpoint
cp brand.json services/cloud/ && docker build -t flowship-cloud services/cloud   # the image for an always-on host (Dockerfile)
node --env-file=.env.cloud-test services/cloud/scripts/grant.mjs --account acct_... --note "Owner account"   # Premium without Stripe, in the store the service uses (--revoke, --list)
```

The Premium model ids, `flow-flagship` (Flagship, the strong tier) and `flow-clipper` (Clipper, the fast one), come from the `models` block of the repository's `brand.json` (`src/models.mjs`). So do the real models behind them (Claude Sonnet 5.5 and Claude Haiku 5.5 from Anthropic, the `upstream` ids) and `premiumRoute`, every company a request passes through: FlowShip's service, OpenRouter, Anthropic. At start the service compares `PREMIUM_MODELS` (strongest first) with the two `upstream` ids and the host of `UPSTREAM_BASE_URL` with the route's; in live mode a difference stops it with one line ("The Premium models set here are not the ones the app says it runs on. Change PREMIUM_MODELS or brand.json."), in test mode it is a warning in the log. When the route goes through OpenRouter, each request names the route's company (`provider: { order: ["anthropic"], allow_fallbacks: false }`), so OpenRouter sends it to Anthropic and no other company. A deployment whose files start at `services/cloud` (the image, or the Vercel project) needs a copy of `brand.json` as `services/cloud/brand.json`: `scripts/cloud-deploy.sh` makes it for Vercel and removes it after, and the image build fails without it. If a running service has no `brand.json`, it logs one line saying so, `/v1/models` and `/v1/chat/completions` answer 503 `models_not_configured`, `/health` says `premium: false`, and sign-in, the account and Stripe's events keep working.

## Stripe modes

One mode per running service. With a test key (`sk_test_`, `rk_test_`) it runs in test mode, as on this Mac. A live key (`sk_live_`, `rk_live_`) runs only when all of these hold, and otherwise the service stops at start with one line that names what is missing: `STRIPE_LIVE=yes`; `PUBLIC_URL` on https at a public address (not loopback, a private address, or a `.local` or `.test` name); `STRIPE_WEBHOOK_SECRET` from the Stripe webhook endpoint (`whsec_`, not `whsec_local_`); `SESSION_SECRET` of at least 32 characters; the remote store, or `DATABASE_PATH` a file, not memory; `STRIPE_PRICE_ID`; `SITE_URL` on https at a public address; `ALLOWED_ORIGINS` set to the site's https address with no localhost entry; and no `STRIPE_API_BASE` at all (tests hand the service a Stripe stand-in as a parameter of `createService`, never as a setting). A renewal that stays unpaid (past due) ends Premium 3 days after it failed (plan.mjs), whatever the dashboard's retry settings, until the invoice is paid; while a renewal is unpaid, a new checkout is refused. Live mode also needs `STRIPE_PORTAL_CONFIGURATION` (the setup command makes it). In test mode `STRIPE_API_BASE` may be only `https://api.stripe.com` or an address on this computer (the tests' stand-in); anything else stops the service at start.

## Checkout and tax

Every purchase is Stripe-hosted Checkout in subscription mode, the flat monthly price paid up front, with flexible billing mode (`checkoutParams` in src/stripe.mjs). The price adds tax on top (exclusive). `STRIPE_MANAGED_PAYMENTS=yes` adds `managed_payments[enabled]=true` (Stripe is the seller of record and collects the tax; the session then carries nothing Managed Payments does not support) and makes no customer up front: the session names the account and ends in 40 minutes, the customer Checkout makes is attached when the purchase completes (only to an account with none, or the same one), and later purchases name it. Two tabs share the open session; a completed purchase not yet applied is found and attached at the next checkout; a second paid plan with another customer is ended at once and the log asks for a refund; `STRIPE_AUTOMATIC_TAX=yes` adds `automatic_tax[enabled]=true` and `customer_update[address]=auto` (Stripe Tax on the owner's registrations); with neither, no tax is collected. Both at once stop the service at start. The product carries the tax code `STRIPE_PRODUCT_TAX_CODE` (default `txcd_10103000`). `STRIPE_LIVE=yes` with a test key is refused too. In live mode every Stripe object and event must say `livemode: true`, in test mode never; anything else is refused, and the service makes only the Stripe calls in `LIVE_CALLS` (src/stripe.mjs). A local webhook secret (`whsec_local_`) works only while `HOST` and `PUBLIC_URL` are on this computer. `stripe-test-mode.mjs`, `forward-events.mjs` and `scripts/stripe-test-key.sh` are for test mode only and refuse live mode.

## Fast first

`GET /v1/models` lists `flow-flagship` (Flagship, the strong tier: plans and hard moments) and `flow-clipper` (Clipper, the fast tier: the step-by-step work), the ids in `brand.json`. A request for `flow-clipper`, or any other id, is served by the fast tier; a request for `flow-flagship` by the strong tier when the allowance can pay for it now, and by the fast tier when it cannot. The service never serves a stronger tier than the one asked for, says which tier served in the header `x-flowship-tier` (`strong` or `fast`, also on a pacing answer, for the tier that would have served), keeps the body in the provider's shape, paces only when even the fast tier cannot be paid, and meters each step at the price of the model that served it. An older app that still sends the earlier strong id is served by the fast tier.

## Plans read back

A Stripe event is applied first and recorded only after its effect succeeded (every effect reads Stripe back, so running one twice is harmless); a failed effect answers 5xx and Stripe retries. `GET /account` re-reads the plan of an account that has a Stripe customer but no Premium from Stripe, at most once a minute per account, and applies it as a webhook would; with Managed Payments an account with no customer yet has its completed sessions searched instead. A paid plan whose row is over an hour old is read from Stripe again when the account asks for models (at most once an hour), so a lost cancellation ends Premium. A Stripe failure leaves the stored state.

## Grants

Premium can be given without Stripe (`scripts/grant.mjs`, from the owner's Mac against the store the service uses; its last line names that store, never the token). A grant is by account number: the service keeps no email or name, and `/account` shows each signed-in owner their number (`account`, with `grant: true` when Premium is a grant). A granted account is Premium for the service and the app, is not offered "Manage plan" and cannot buy a second plan; revoking a grant ends Premium at once unless a paid plan is active. A grant never touches Stripe.

## Browsers

The site calls `GET /health`, `GET /account`, `POST /billing/checkout` and `POST /billing/portal` from a visitor's browser, on another origin. These routes (and `POST /auth/logout`) answer an origin in `ALLOWED_ORIGINS` with CORS headers, credentials allowed, and answer its preflight; any other origin gets none. `/health` says only whether Premium can be bought now (`{"ok":true,"premium":true}`); what is missing is in the log and on the service's own page (`/`), which shows the mode and the details only to a request from this computer (a loopback address and no proxy header); anyone else gets the name and ok.

Settings come from the environment only; `.env.example` at the top of the repository lists them. The owner's steps are in `docs/flow-upgrade/owner-steps-paid.md`.

## Storage

One storage interface, every method awaited (`src/store.mjs` chooses): the SQLite file (`src/db.mjs`, on this Mac or a host with a disk) or, when `SUPABASE_URL`, `SUPABASE_PUBLISHABLE_KEY` and `FLOWSHIP_DB_TOKEN` are all set, the remote store (`src/db-remote.mjs`): the database's one door, `POST {SUPABASE_URL}/rest/v1/rpc/flowship_rpc` with the public key and the service's token (`services/cloud/sql/001_storage.sql`). Both give the same rows and the same pacing math. Pacing steps are whole: `reserve` and `settle` each run as one transaction, and `settle` adds the request's usage. A model request takes three storage calls (the session with its pacing state, reserve, settle). What one process kept in memory is in the store: the rate limits (keyed hashes, never addresses), and the billing lease around a purchase start. Each database token has a role (`flowship.role_ops`): the service's token runs only the service's ops (a slot over the account's limit is given back by a settle of nothing), and the owner's commands (`grant.mjs`, `usage-report.mjs`) run on the owner's token with the owner's ops; an op outside a token's role answers "This token may not do that." A remote call has 5 seconds; only reads are tried once more; a failed call answers 503 with a plain sentence and logs the op and the status, never the arguments or the token. A reservation older than 20 minutes (longer than any request may run) is charged in full at its account's next reserve, so a stopped instance never leaves a request uncharged; SQLite also charges leftovers at start.

## On Vercel

`api/index.mjs` is the one function (`vercel.json` rewrites every path to it): a Node handler that builds the service once per instance and reuses it, with the remote store (Vercel has no disk). `NODEJS_HELPERS=0` (the go-live command sets it) keeps Vercel's request helpers off, so the service reads every body itself (the Stripe webhook is verified on its raw bytes) and streams model output as it comes. A function may run 5 minutes (`FUNCTION_LIMIT_MS`), the provider call 4 (`REQUEST_LIMIT_MS`), and a reservation counts as left behind after 20; every request is charged before its reply's last byte, since Vercel may stop a function once it has answered. A start that fails answers 500 with one plain line and logs why, never a value; the failure is not kept, so the next request after 5 seconds tries again. No build step and no `package.json`; `sh scripts/cloud-deploy.sh` deploys it (the go-live command runs it too), with a copy of the repository's `brand.json` that it removes after; `.vercelignore` uploads only `api`, `src`, `pricing`, `public`, that `brand.json` and `vercel.json`, and static files come from `public/` alone, which holds only `robots.txt` (without an output directory Vercel would serve the source as it is). `TRUST_PROXY` is 1 there by default. `src/server.mjs` runs the same service on this Mac.

## Run one instance

With the SQLite file, the service runs as **a single instance** with one database file (the remote store serves any number of instances). The pace bucket and the reservations of running requests live in that database, and the instance that starts charges whatever a stopped instance left running. Two instances on one database file would pace the same accounts twice and could undercount; several files would give each account several buckets. The remote store is the shared store with whole-step updates that lets the service scale out.

## Proxies

The sign-in, new-account and checkout limits count callers by address (checkouts also per account). Behind a proxy, set `TRUST_PROXY` to the number of proxies in front of the service that append to `X-Forwarded-For`. The service then takes the entry the outermost of them appended, counted from the end; anything before it was written by the caller and is ignored, so a caller cannot rotate it or write someone else's address there.

- One proxy or load balancer (Fly.io, Render, Railway, Heroku, a single nginx): `TRUST_PROXY=1`.
- Cloudflare in front of one of those: `TRUST_PROXY=2`.
- Vercel: 1, the default there.
- No proxy (the service faces the internet itself): leave it unset.

Check it once after deploying: an address in the request log that is the proxy's own means the number is too low. Without `TRUST_PROXY` behind a proxy, every caller shares the proxy's address, so the whole service gets 10 new accounts an hour and 30 sign-in starts per 10 minutes in total.

## What it keeps

Counts only: per account and day, requests, tokens, cost and overage. No prompts, replies, names or email addresses, and the Google account id only as a keyed hash. Logs hold the method, the path without its query, the status and the time; provider and Stripe errors are logged as a status and Stripe's error code, and the client gets a plain sentence. The database file is created 0600 in a 0700 folder.
