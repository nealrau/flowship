# Owner steps: accounts and Premium (idea 8)

Parts 1 to 4 run in **Stripe test mode** on this Mac. No real card is charged until the last part, Going live, and that part is yours alone. The code for live mode is ready: the service takes a live key only on Vercel (or another host) with every live setting in place (Going live), and refuses to start otherwise, with one line that names what is missing.

Test keys go into a file named `.env` at the top of the repository (copy `.env.example`). `.env` is never committed. A live key never goes into `.env`: only the go-live command uses it (Going live, L3), and it goes from there into Vercel's secret settings. Never paste a key into a chat, an issue, or a commit.

## Part 1. Stripe test mode (about 10 minutes)

1. Sign in at https://dashboard.stripe.com with the Figment Imaginative account. Turn on **Test mode** (the switch at the top, or open a sandbox).
2. Developers, API keys: reveal the **Secret key** (starts with `sk_test_`). In `.env` set `STRIPE_SECRET_KEY=` to it. A restricted key (`rk_test_`) also works if it may write Customers, Checkout Sessions, Customer portal sessions, Products, Prices, Subscriptions and Payment methods, and read Events and Invoices.
   The safe way to do steps 2 and 3 together: click the key in Stripe to copy it, then run `sh scripts/stripe-test-key.sh`. It saves the key from the clipboard into `.env` without showing it, refuses a live key, clears the clipboard, runs the check of step 3 and saves the price id it prints.
3. Run the test-mode check from the repository folder:
   `node --env-file=.env services/cloud/scripts/stripe-test-mode.mjs`
   It creates the product "FlowShip Premium" and its $12 monthly price (lookup key `flowship_premium_monthly`), opens a Checkout Session, pays with Stripe's test card, turns Premium on through Stripe's events, cancels, and checks that Premium is off. It prints `STRIPE_PRICE_ID=price_...`: put that line in `.env`. This is check 8.7.
4. Settings, Billing, Customer portal (test mode): turn it on, allow customers to cancel and to update the payment method, and save. The "Manage plan" button opens this page.
5. Webhooks for local testing. Either way, the service and the event source must use the same `STRIPE_WEBHOOK_SECRET` from `.env`.
   - **Without the Stripe CLI** (it cannot be installed on a network that blocks GitHub): run `node --env-file=.env services/cloud/scripts/forward-events.mjs` in its own terminal. It is for **local test mode only**: it refuses a live key and `STRIPE_LIVE=yes`, delivers only to this Mac, never follows a redirect, and stops on Ctrl+C. It reads new events from Stripe's API with your test key every 2 seconds and delivers each one, once and in order, to the local service on port 8787, signed with `STRIPE_WEBHOOK_SECRET`. `sh scripts/stripe-test-key.sh` writes a random local one (`whsec_local_...`) into `.env` when there is none; the service accepts a local secret only while it runs on this Mac (`HOST` and `PUBLIC_URL` on 127.0.0.1, localhost or ::1). When the forwarder starts again after a stop, it delivers the events of the five minutes before it; events from while it was stopped that are older than five minutes at its restart are not delivered. If a purchase made in that time does not show, cancel it in the Stripe dashboard (test mode) and buy again.
   - **With the Stripe CLI** (https://docs.stripe.com/stripe-cli): run `stripe login` and `stripe listen --forward-to localhost:8787/stripe/webhook --events checkout.session.completed,checkout.session.async_payment_succeeded,checkout.session.async_payment_failed,customer.subscription.created,customer.subscription.updated,customer.subscription.deleted,invoice.paid,invoice.payment_failed,payment_intent.processing,payment_intent.succeeded,payment_intent.payment_failed,charge.dispute.closed`. It prints a signing secret (`whsec_...`): set `STRIPE_WEBHOOK_SECRET=` in `.env` to it.
   - A hosted service never uses either of these: it gets Stripe's real webhooks (Going live, L3). Optional: `node --env-file=.env services/cloud/scripts/stripe-test-mode.mjs --wait-webhook` with `stripe listen --forward-to localhost:8788/stripe/webhook` proves Stripe's own signatures end to end.

## Part 2. Sign in with Google (about 10 minutes)

1. Open https://console.cloud.google.com, create a project "FlowShip".
2. APIs and services, OAuth consent screen: User type External, app name FlowShip, your support email, scope `openid` only (no email or profile scope is needed). Add yourself as a test user while the app is in testing.
3. Credentials, Create credentials, OAuth client ID, type **Web application**. Authorized redirect URI: `http://localhost:8787/auth/google/callback`. Copy the Client ID and Client secret into `.env` as `GOOGLE_CLIENT_ID=` and `GOOGLE_CLIENT_SECRET=`.
4. In `.env` set `SESSION_SECRET=` to a long random value, for example the output of `openssl rand -base64 48`. Keep it: changing it later signs everyone out and disconnects accounts from their Google sign-in.

## Part 3. The models Premium uses

1. Create a key at https://openrouter.ai (Keys), add some credit, and set `UPSTREAM_API_KEY=` in `.env`. Premium uses Claude Sonnet 5.5 and Claude Haiku 5.5 through it (docs/pricing.md). To use Anthropic directly instead, set `UPSTREAM_BASE_URL` to an OpenAI-compatible Anthropic endpoint and `PREMIUM_MODELS` to its model names, then run `node services/cloud/scripts/pricing.mjs --check`.

## Part 4. Try it all (check 8.8)

1. Start the service: the `cloud` entry in `.claude/launch.json` (port 8787), or `node --env-file=.env services/cloud/src/server.mjs`. It prints what is still missing.
2. Keep the event source from Part 1, step 5 running: `node --env-file=.env services/cloud/scripts/forward-events.mjs` without the Stripe CLI, or `stripe listen` with it. A hosted service uses Stripe's real webhooks (Going live), never the forwarder.
3. Open the site (port 4321), Pricing, **Sign in with Google**, then **Get Premium**. Pay with the test card `4242 4242 4242 4242`, any future date, any CVC, any postcode.
4. Open the app (a debug build talks to `http://127.0.0.1:8787`), Settings, Account and plan, **Sign in with Google**. The browser opens, you sign in, and the app shows "Premium is active". Home shows the PREMIUM badge after your name.
5. Manage plan, cancel the subscription. After Stripe's event arrives, the badge goes away and the app shows Free.

## Going live (only when you decide)

The service runs on Vercel (the project `flowship-cloud` in the team `veramast`, region iad1) at `https://api.flowship.figmentimaginative.com`, with its data in the database (`services/cloud/sql/001_storage.sql`). The project and the database are made and tested. What is left is yours, and most of it is one command on your Mac, `sh scripts/go-live.sh`: it never prints a key, and a live key exists only in its memory (lead decision L35). Nothing here charges anyone until L7, where you buy Premium yourself.

Your whole part: choose who collects the tax (L1), create the restricted key (L2), run the go-live command and copy two keys when it asks, or three if the webhook endpoint already exists (L3), then the dashboard settings for failed renewals (L4), and lower the key's rights (L5).

### Before you sell

The Premium card says "Unlimited, paced after heavy use". After heavy use a usual Agent step waits about 8 minutes (docs/pricing.md), so "Unlimited" could be judged misleading even though "paced" always stands beside it: decide whether to keep the word, or take advice first.

### L1. The Stripe account, and who collects the tax

In the Stripe dashboard, switch to live mode and check the account is activated (business details, bank account; charges and payouts enabled). Put terms of service, a privacy note (the service stores no email or name; Stripe holds the billing details) and a refund policy on the site.

The price is $12.00 a month with tax added on top where it applies. Choose one of three; the service refuses to start with both of the first two:

1. **Managed Payments (Stripe's plan for this business).** Stripe is the seller of record: it collects and pays sales tax, VAT and GST in more than 80 countries, handles fraud, disputes and payment support, and sends the receipts and invoices, for 3.5 percent on top of the processing fee (already counted in docs/pricing.md). Activate it first: Stripe dashboard, Settings, **Managed Payments**; Stripe reviews eligibility. Only after Stripe has approved it, set `STRIPE_MANAGED_PAYMENTS=yes` in Vercel (Project, Settings, Environment Variables, Production) and run the go-live command again (a checkout with it fails until then). What changes for your customers: their card statement reads `LINK.COM* <your statement descriptor>`; the checkout page is on Stripe's own domain (no custom domain); they can also manage the order on Link's site, and "Manage plan" still works; Stripe may refund a payment within 60 days and answers disputes itself (the plan follows Stripe's events, so Premium ends with the subscription).
2. **Stripe Tax, on your own registrations.** Stripe dashboard, Tax: set your origin address and add a registration for each place you must collect tax; then set `STRIPE_AUTOMATIC_TAX=yes` in Vercel the same way. Checkout then asks for the address it needs and adds the tax. Filing and paying it stays yours.
3. **Neither.** No tax is collected on any purchase. Whether you owe sales tax, VAT or GST, and paying it, is then your responsibility alone.

### L2. The restricted live key

1. Stripe dashboard, live mode, Developers, API keys, **Create restricted key**. Name: `FlowShip cloud service`.
2. Tick exactly these, and leave every other resource at None. The list is every Stripe call the service and the setup command make in live mode (`LIVE_CALLS` in services/cloud/src/stripe.mjs and `SETUP_CALLS` in scripts/stripe-live-setup.mjs; the service refuses any other call, and a test checks this list against them):

| Resource | Access | Calls |
|---|---|---|
| Customers | Write | create a customer (no email or name), read it back |
| Checkout Sessions | Write | open a checkout, list the open ones |
| Customer portal | Write | open "Manage plan"; the setup command makes and checks its configuration |
| Subscriptions | Write | read and list them, end an unfinished one or one with a lost dispute |
| PaymentIntents | Read | see a payment still processing or waiting for the bank |
| Invoices | Read | see an unpaid renewal before a new purchase |
| Charges | Read | the charge behind a lost dispute |
| Disputes | Read | read a closed dispute back from Stripe |
| Prices | Write | the setup command: find or create the $12.00 monthly price, tax on top |
| Products | Write | the setup command: find or create "FlowShip Premium" and set its tax code |
| Webhook Endpoints | Write | the setup command: check the webhook endpoint, and create it when there is none |

3. Create the key, and leave it in Stripe for now: do not paste it anywhere. The go-live command asks you to copy it.

### L3. The go-live command

In the repository folder on your Mac, signed in to Vercel (`vercel login`, once), run:

```
sh scripts/go-live.sh
```

Before you copy any key: turn off Universal Clipboard (System Settings, General, AirDrop & Handoff, Handoff) and quit any clipboard-history app. The clipboard is the one place the command cannot protect. Ctrl+C stops it at once, at any step.

First it checks that no Git repository is connected to the Vercel project (a push would deploy whatever settings are in place); if one is, it stops and says how to disconnect it. Nothing is sent to Vercel before Step 4. Then it prints these steps, numbered as below:

1. **Step 1, the Stripe key.** When it says "Waiting for the restricted live key", copy the key in Stripe (the one that starts with `rk_live_`). It picks it up by itself and clears the clipboard. A secret key (`sk_live_`) is refused: a restricted key limits what a leak can do. A test key is refused too.
2. **Step 2, the setup command (below).** It runs with the key in that one process and asks **Type yes to go on** once. Type `yes`. If the webhook endpoint existed already (Stripe shows a signing secret only when it makes one), it says "Waiting for the webhook endpoint's signing secret": in Stripe, Developers, Webhooks, open the endpoint, reveal its signing secret (`whsec_...`) and copy it.
3. **Step 3, the model provider's key.** When it says "Waiting for the model provider's key", copy your OpenRouter key on openrouter.ai, Keys (it starts with `sk-or-v1-`; add some credit there first). If Vercel has the key already, it says so and goes on.
4. **Step 4, the settings for Vercel.** With everything gathered and checked, it sends Vercel's production settings, each value on stdin and never shown: `NODEJS_HELPERS=0` when missing, `STRIPE_PRICE_ID`, `STRIPE_PORTAL_CONFIGURATION`, `STRIPE_WEBHOOK_SECRET` and `UPSTREAM_API_KEY` (sensitive), then `STRIPE_SECRET_KEY` (sensitive) and `STRIPE_LIVE=yes` last. If a send fails it stops, names the settings in place, and nothing is live: run it again.
5. **Step 5, the deployment.** It deploys at once (with `scripts/cloud-deploy.sh`, which also carries the repository's `brand.json`, the model names).
6. **Step 6, is Premium open?** It reads the health address. The last line says **Premium is open**, or which settings Vercel still lacks. The others (`SESSION_SECRET`, `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET`, `PUBLIC_URL`, `SITE_URL`, `ALLOWED_ORIGINS`, `TRUST_PROXY` and the three database settings) come from `sh scripts/cloud-setup.sh` (it needs `.env` and `.env.cloud-test` on your Mac); if one is named, run that and then this command again.

Each step can be run again: a step that is done says so and goes on, so after a fix you simply run the command again.

### The webhook endpoint and its signing secret

The setup command makes the endpoint when there is none, so you do not click through the dashboard for it. For the record, and for the second way below:

1. Endpoint URL: `<PUBLIC_URL>/stripe/webhook` exactly (on Vercel: `https://api.flowship.figmentimaginative.com/stripe/webhook`).
2. API version: `2026-11-18.endive` (it cannot be changed later).
3. Events, exactly these twelve (the list in `WEBHOOK_EVENTS`, services/cloud/src/stripe.mjs): `checkout.session.completed`, `checkout.session.async_payment_succeeded`, `checkout.session.async_payment_failed`, `customer.subscription.created`, `customer.subscription.updated`, `customer.subscription.deleted`, `invoice.paid`, `invoice.payment_failed`, `payment_intent.processing`, `payment_intent.succeeded`, `payment_intent.payment_failed`, `charge.dispute.closed`.
4. Its signing secret (`whsec_...`) goes into the service's secret settings as `STRIPE_WEBHOOK_SECRET`. The go-live command does that for you: from the setup command when it makes the endpoint, or from your clipboard when the endpoint existed already (the endpoint's page in Stripe, Reveal).

### The setup command, once

`services/cloud/scripts/stripe-live-setup.mjs` runs inside the go-live command (on the second way below you run it yourself). It needs `STRIPE_SECRET_KEY`, `STRIPE_LIVE=yes`, `PUBLIC_URL` and `SITE_URL`, and refuses `STRIPE_API_BASE`.

1. It reads what Stripe holds, then asks **Type yes to go on** once for everything it creates or changes: the product "FlowShip Premium" with tax code `txcd_10103000` (Software as a service, personal use; it sets the code on an existing product too, and says when the product is ready for Managed Payments and Stripe Tax), the $12.00 monthly price with tax added on top (lookup key `flowship_premium_monthly`; this cannot be changed later), the customer portal configuration that "Manage plan" opens (invoice history, card update, and cancel at the end of the period, nothing else), and, given `--secret-file <path>`, the webhook endpoint above, whose signing secret it writes only to that new file. It never creates a customer, a subscription or a charge, and never prints a key or a secret.
2. It ends with `Nothing is missing on Stripe's side.` (exit 0), or lists what is missing.
3. It prints `STRIPE_PRICE_ID=price_...` and `STRIPE_PORTAL_CONFIGURATION=bpc_...` (the go-live command sends both to Vercel).

### L4. Failed renewals

Stripe dashboard, live mode, Settings, Billing, **Revenue recovery** (in older dashboards: Settings, Billing, Subscriptions and emails):

1. Retries: turn on **Smart Retries**, with Stripe's recommended policy (up to 8 tries within 2 weeks).
2. Emails: turn on the emails for **failed card payments** and for **payments that need the card holder's confirmation** (3D Secure), with Stripe's link to update the card or confirm.
3. Subscription status: **If all retries for a payment fail, cancel the subscription**.

Whatever these say, the service ends Premium when a renewal is still unpaid 3 days after it failed, and gives it back the moment the invoice is paid (Stripe keeps retrying for up to 2 weeks). While a renewal is unpaid the account cannot buy a new plan: it pays the invoice, or updates the card, in Manage plan. The grace is short because each grace day is allowance on top of the month paid (docs/pricing.md).

### L5. Lower the key's rights

After the go-live command says Premium is open, nothing needs to change prices, products or webhook endpoints any more: the running service never calls them, and the setup command only reads them when everything exists. In Stripe, API keys, the restricted key, Edit: set **Prices**, **Products** and **Webhook Endpoints** to **Read**, and save. (Set them back to Write before running the go-live command again for a new price or endpoint.)

### L6. The app and the site

The release workflows build the app with the repository variable `FLOWSHIP_CLOUD_URL`, and with `https://api.flowship.figmentimaginative.com` when it is not set, so a release needs nothing more. A build you make by hand needs `FLOWSHIP_CLOUD_URL=https://api.flowship.figmentimaginative.com` in its environment. Build the site with `VITE_CLOUD_URL` set to the same address. `ALLOWED_ORIGINS` in Vercel must hold the site's exact address (`https://flowship.figmentimaginative.com`), or the browser cannot read the service. Google's OAuth client needs the redirect URI `https://api.flowship.figmentimaginative.com/auth/google/callback`, and its consent screen published.

### L7. The first real purchase, your own (check 8.11)

1. On the site, Pricing, **Sign in with Google**, then **Get Premium**, and pay $12.00 with your own card on Stripe's page.
2. While it is active, check: the site's Pricing shows "Your plan" and **Manage plan**; the app (a release build), Settings, Account and plan, shows "Premium is active" and the FLOWSHIP PREMIUM logo, and Home shows the PREMIUM badge after your name; an Agent task with no key marked In use runs on Premium; in the Stripe dashboard (live) the payment succeeded, the subscription is active, and the webhook endpoint shows every delivery answered 200. Open the payment's fee details too: they show whether Stripe took the card fee (and, with Managed Payments, its 3.5 percent) on $12.00 or on the total with tax. docs/pricing.md counts them on the total with the highest tax rate (27 percent), so either way the calculation holds; if Stripe uses $12.00, it is cautious.
3. Refund it: Stripe dashboard, live mode, Payments, that payment, **Refund**, the full $12.00. Stripe does not return its own fee for a refunded payment (about $0.65 here).
4. Cancel it: **Manage plan** in the app or on the site, Cancel (or in the dashboard, the subscription, Cancel immediately). A refund alone does not end the plan.
5. Check that Premium goes away in the app and on the site after Stripe's event arrives.

### L8. Your own Premium (a grant, check 8.12)

Do this after L7: a granted account cannot buy, so the first real purchase comes first. The service keeps no email or name, so a grant is by the account number, and there is no shell on Vercel, so you give it from your Mac.

1. Find your account number: sign in with your Google account on the site (Pricing, **Sign in with Google**) or in the app (Settings, Account and plan, **Sign in with Google**). Both show **Account number** `acct_...` with a **Copy** button.
2. In the main repository folder on your Mac: `node --env-file=.env.cloud-test services/cloud/scripts/grant.mjs --account acct_... --note "Owner account"`. The note says why, never a name or an email. It writes to the database the service uses (its last line says `Store: the remote store at ...`), never touches Stripe, and works while the service runs.
3. Check: reload the site or bring the app to the front. Both show "Premium is active, given by FlowShip", without "Manage plan".
4. The same command with `--list` shows every grant; with `--revoke --account acct_...` it takes one back, and Premium ends at once unless that account also has a paid plan.

### L9. While it runs

Check `node --env-file=.env.cloud-test services/cloud/scripts/usage-report.mjs` now and then: a growing overage means the price snapshot is out of date (`node services/cloud/scripts/snapshot-prices.mjs`, then `pricing.mjs --check`). To roll the signing secret, put both secrets in `STRIPE_WEBHOOK_SECRET`, comma-separated, until Stripe stops using the old one.

### The second way: an always-on server with a disk

If the service ever moves off Vercel: `docker build -t flowship-cloud services/cloud` (Node from `.node-version`, no build step, the non-root user `node`), a persistent folder at `/data` writable by uid 1000 (the database is `/data/cloud.sqlite`; or set the three remote store settings instead), **exactly one instance** with the SQLite file, HTTPS forwarded to port 8787, and a health check on `GET /health` (it never calls Stripe). Secrets in the host's secret settings: `STRIPE_SECRET_KEY`, `STRIPE_WEBHOOK_SECRET`, `SESSION_SECRET`, `GOOGLE_CLIENT_SECRET`, `UPSTREAM_API_KEY` (and `FLOWSHIP_DB_TOKEN` with the remote store). Plain: `STRIPE_LIVE=yes`, `STRIPE_PRICE_ID`, `STRIPE_PORTAL_CONFIGURATION`, `PUBLIC_URL`, `SITE_URL`, `ALLOWED_ORIGINS`, `GOOGLE_CLIENT_ID`, `TRUST_PROXY` (services/cloud/README.md, Proxies). Run the setup command there as a one-off: `echo yes | node scripts/stripe-live-setup.mjs --secret-file /data/webhook-secret`, put what it prints and the secret file's content into the host's settings, delete the file, restart. On the host itself, `curl http://127.0.0.1:8787/` shows what is missing; anyone else sees the name and ok.
