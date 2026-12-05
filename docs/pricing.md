# FlowShip pricing

Two plans. Everything in FlowShip is free; Premium adds the models, not features.

The two cards, word for word as the site and the app show them (`PLANS` in `packages/ui/src/PlanBadge.tsx`; the copy check compares them):

**Free**, free:
- Everything in FlowShip: dictation, Flow, Agent, Code, Ghost mode.
- Your own key for cloud models.
- No account needed.

**Premium**, $12 a month (tax added on top where it applies), with a Google account:
- Everything in Free.
- No key needed: FlowShip provides the models for Agent and Flow.
- Unlimited, paced after heavy use.

Code mode uses your own key on both plans, because coding sessions use far more tokens than Agent and Flow tasks. A key you marked "In use" always comes before Premium.

## How pacing works

Premium is $12 a month, with tax added on top where it applies. Premium covers Agent and Flow; Code mode stays on your own key. It has two models, named in `brand.json`: Flagship, the strong one (id `flow-flagship`, on Claude Sonnet 5.5 or GPT-6.2 Sol), and Clipper, the fast one (id `flow-clipper`, on Claude Haiku 5.5 or GPT-6 Luna). Premium runs on Claude Sonnet 5.5 and Claude Haiku 5.5 from Anthropic, or GPT-6.2 Sol and GPT-6 Luna from OpenAI. What a task sends goes through FlowShip's service to Anthropic (directly or through OpenRouter) or to OpenAI (`premiumRoute` in `brand.json`; through OpenRouter the service asks for Anthropic and no other company). Each answer names the real model that served it (the header `x-flowship-model`) and the company it went to (`x-flowship-provider`).

The service holds a key for each of the three providers and spreads the use between them by money spent: a request goes to the provider that cost least this month, with its fee. An account stays on its provider while its last request was less than 10 minutes ago, so a task keeps one provider and its prompt cache stays warm. When a provider refuses before any model ran (400, 401, 402, 403 or 429) or cannot be reached, the same request goes to the next provider, nothing is charged for the refused try, and that provider is left out for 5 minutes. The two tiers cost the same on each provider (the table below), so every figure on this page holds whichever provider serves. There is no monthly cap and no extra charge. One step can carry up to 200 KB of text and 6 images; a larger one is refused with a plain message (code `premium_request_too_large`) and needs your own key. The strongest model takes a step only when its text is 64 KB or less; a larger step, up to the 200 KB limit, always runs on the fast model. Each Premium account has a bucket of model time, counted in what the models cost. It refills a little every minute, and it holds enough for a busy hour.

Fast first. Flow does the step-by-step work on the fast tier (`flow-clipper`) and asks the strong tier (`flow-flagship`) for a plan, after two failed steps, or when the fast one asks for help. The service serves the strong tier only when it is asked for and the bucket can pay for it now; otherwise the fast tier answers, and the answer says so (the header `x-flowship-tier`), so Flow can tell you in one plain line. It never serves a stronger tier than the one asked for, and it paces only when even the fast tier cannot be paid. Each step is metered at the price of the model that served it, at the provider that served it. Heavy use means more than about 170 Agent steps a day, day after day; a busy day of 10 Agent tasks is about 72 steps.

After very heavy use Flow paces itself, and the waits are real. Once the bucket is empty, each step waits until the bucket has refilled what the step before it cost, so the wait grows with the size of the request: about 8 minutes per Agent step of a usual size (about 5 minutes with prompt caching), about 95 minutes per step for the largest requests, and about 110 seconds per polished dictation. The first step after the bucket runs out waits until the bucket covers what that step is expected to cost: up to about 225 minutes per step for the largest request the service accepts (200 KB of text, 6 images, cache writes at the 1-hour price), about 20 minutes for a usual one (table below). Steps that wait at the same time, such as the planner or a Buddy beside a task step, go one after another: each waits for its own share, so the second of two of the largest waits up to about twice as long. From an empty bucket a step always waits on the fast tier. A request that is billed above its estimate is paid back by waiting too; in the most extreme case (two of the largest requests billed at the highest possible count) that is up to about 81 hours. Waiting costs nothing.

| Request size (text, plus one screenshot) | Each step waits | With caching | First step after the bucket runs out |
|---|---|---|---|
| Short, 4 KB | 5.2 min | 4.6 min | 14.2 min |
| Typical, 10.5 KB | 8.1 min | 4.9 min | 17.9 min |
| Long, 60 KB | 30.2 min | 7.1 min | 45.5 min |
| Size limit, 200 KB | 92.7 min | 13.3 min | 123.6 min |

What a day holds, without counting prompt caching: about 8 Agent steps on the strongest model (Flagship), or about 170 on the fast one (Clipper), or about 780 dictations polished by Flow, plus a burst on top. Prompt caching (below) usually triples these numbers.

`node services/cloud/scripts/pricing.mjs` prints each of these numbers, and its `--check` fails when this page, the site, the app or the plan list say something else.

## The calculation

Run it: `node services/cloud/scripts/pricing.mjs` (add `--check` to fail when the price does not pay). It reads the dated price snapshot in `services/cloud/pricing/` and works offline. Refresh the snapshot with `node services/cloud/scripts/snapshot-prices.mjs`.

Prices from the snapshot of 2026-12-04 (`snapshot-2026-12-04b.json`, US dollars per million tokens): Anthropic's pricing page (platform.claude.com/docs/en/about-claude/pricing), OpenAI's (developers.openai.com/api/docs/pricing), and OpenRouter's list, which matches Anthropic's for the Claude models; all read 2026-12-04.

| Model | Provider | Input | Cache write | Cache read | Output | Provider fee |
|---|---|---|---|---|---|---|
| Claude Sonnet 5.5 (strongest) | Anthropic | 2.00 | 2.50 (5 min) | 0.10 | 10.00 | none |
| Claude Sonnet 5.5 (strongest) | OpenRouter | 2.00 | 2.50 (5 min) | 0.10 | 10.00 | 5.5% |
| GPT-6.2 Sol (strongest) | OpenAI | 2.00 | 2.50 (30 min) | 0.10 | 10.00 | none |
| Claude Haiku 5.5 (economical, prompts up to 100,000 tokens) | Anthropic | 0.10 | 0.125 (5 min) | 0.01 | 0.50 | none |
| Claude Haiku 5.5 (economical, prompts up to 100,000 tokens) | OpenRouter | 0.10 | 0.125 (5 min) | 0.01 | 0.50 | 5.5% |
| GPT-6 Luna (economical, prompts up to 272,000 tokens) | OpenAI | 0.10 | 0.125 (30 min) | 0.01 | 0.50 | none |

GPT-6.2 Sol and GPT-6 Luna were chosen because they cost the same as Claude Sonnet 5.5 and Claude Haiku 5.5 for each tier, so no tier costs more on OpenAI. OpenAI caches prompts by itself and charges 1.25 times the input price for a cache write; when its answer does not say how many tokens it wrote, every uncached input token is charged as a write. Reservations use the most expensive model of each tier among the providers that are set. The bucket counts model prices; the provider fee is the business's cost, and the profit rule counts the highest one (OpenRouter's 5.5 percent) on every request, whichever provider serves.

### Money in, per month

Every payment fee is counted at its highest. Managed Payments (Stripe as the seller of record: sales tax, VAT and GST, fraud, disputes, payment support) costs 3.5 percent on top of the card fee; it is counted whether it is on or off, so the calculation holds either way. Tax itself is added on top of the price and is not FlowShip's money, but the card fee and the Managed Payments fee may be taken on the total with tax. So both are counted on $15.24, the price with the highest tax rate assumed (27 percent): Hungary's standard VAT rate, the highest standard VAT rate in the European Union (the European Commission's table "VAT rates applied in the Member States of the European Union", taxation-customs.ec.europa.eu). No other country we sell to is known to charge a higher standard VAT or GST on software; if one does, raise `highestTaxRate` in services/cloud/src/plan.mjs. The first real invoices show which base Stripe uses (owner steps, Going live).

| | |
|---|---|
| Price | $12.00 |
| Card fee, highest case (2.9% + 1.5% foreign card + 1% currency conversion + 0.7% Billing, of $15.24, + $0.30) | -$1.23 |
| Managed Payments, 3.5% of $15.24 (counted whether it is on or off) | -$0.53 |
| Left after the payment fees | $10.24 |
| At most 60 percent of that for models | $6.14 |

Stripe's fees are from stripe.com/pricing, read 2026-12-04; the Managed Payments fee is from Stripe's Managed Payments documentation. A usual domestic card costs less ($0.85 on $15.24); the calculation uses the highest case.

**The profit rule** (lead decision L29): the most one subscriber can cost in models for each month paid (the bucket's burst, a month's refill, the refill of the grace days after a failed renewal, and the largest overages, with the provider's fee) is at most 60 percent of what is left after the payment fees. The rest is the margin; there is no separate reserve. `pricing.mjs --check` fails when the rule does not hold.

Why the grace counts: when a renewal fails, Premium stays for 3 days while Stripe retries the card, and comes back the moment the invoice is paid. Someone who lets every renewal fail and buys again (with a new account: the same account cannot buy while a renewal is unpaid) gets a month and the grace days for each $12. With the earlier 15-day grace that was 46 days of allowance per $12, about $8.53 in models with the provider's fee: over the rule. The grace is now 3 days and the monthly refill $4.00 (it was $4.50): together the most the rule allows. Keeping the 15 days would have needed a refill of $2.75, a third less for every subscriber; keeping the $4.50 refill breaks the rule even with no grace, once the fees are counted on the total with tax.

### Worst case: any user, any models

| | |
|---|---|
| Bucket burst | $1.00 |
| Refill, $0.129 a day for 31 days | $4.00 |
| Refill of the 3 grace days after a failed renewal | $0.39 |
| Largest overages: two requests at once, $0.207 each | $0.41 |
| Model cost at most | $5.80 |
| With the provider's 5.5% credit fee | $6.12 |
| Left for the business, at least | $4.12 |

In one line: **$12.00 - $1.23 card fee - $0.53 Managed Payments = $10.24 left; ($1.00 burst + $4.00 refill + $0.39 grace + $0.41 largest overages) x 1.055 = $6.12, at most 60 percent of what is left ($6.14); at least $4.12 stays with the business.**

In words: after the highest card fee and Managed Payments, both counted on $15.24, the price with the highest tax rate assumed (27 percent), $10.24 is left. One account is charged at most $5.39 of model time for each month paid, counting the 3 days Premium stays after a failed renewal, plus at most $0.41 for requests that cost more than their estimate: $5.80, or $6.12 with the provider's fee, at most 60 percent of what is left. The refill was $7.75 before L29 and $4.50 before the grace was counted; it is $4.00 so that the worst case stays within the rule.

### The bound, and what could still exceed it

What one account is charged in any 31 days is at most **burst + refill + the largest overages of the requests that can run at once = $5.41**, at the snapshot's prices. Why:

- **Reservations are estimates.** A request starts only when the bucket, minus what running requests have reserved, holds what the request is expected to cost: its text at 2.5 bytes of request JSON per token (a little more tokens than the providers usually bill), 2,500 tokens per image, a 2,000-token allowance for the provider's own preamble, all at the cache-write price, and 1,024 output tokens (at most the output cap). The long-prompt price applies from the estimated token count. Only image parts of the exact shapes providers accept count as images; everything else counts byte for byte.
- **An estimate can be low, so every request has a size limit.** A request may carry at most 200 KB of text (64 KB for the strongest model, larger requests use the fast one) and 6 images, and at most 4,096 output tokens. Six images (not more) keep the largest request's estimate below the fast model's long-prompt price, so even the worst first wait stays under two hours. At one token per byte (no tokenizer makes a token of less than one byte), 2,500 tokens per image and the long-prompt price, the most one request can be billed above its reservation is $0.184 on the strongest model and $0.207 on the fast one. Two requests can run at once per account, so the overage in the worst case is $0.41.
- **Overages are paid back by waiting.** A cost above the reservation is charged in full: it takes the bucket below zero, and no request starts again until the refill has paid it back. Each overage is charged on its own, so two at once are both counted. They are recorded in the usage table, and `node services/cloud/scripts/usage-report.mjs` prints the total.
- **The caller cannot widen a request.** Only these fields are forwarded: messages, tools (function tools only; server-side tools such as web search are refused), tool_choice, parallel_tool_calls, cache_control, response_format, stop, temperature, top_p, top_k, seed, frequency and presence penalties, and stream. Anything that could pick another model or provider (`models`, `route`, `provider`), ask for several answers (`n`), or add paid extras (`plugins`, web search, `service_tier`, audio, `prediction`, `reasoning` budgets) is dropped. Every output cap the caller sends is folded into one cap, never above 4,096 (`max_tokens` for OpenRouter and Anthropic, `max_output_tokens` for OpenAI, where it includes the model's reasoning). Each provider gets only the fields it accepts: Anthropic and OpenAI get no sampling fields, and the caller can never pick the provider or the model.
- **Every request that reached the provider is charged:** its real usage when the usage arrives, and its whole reservation when it does not (the client went away, the provider failed in the middle, a 408 or 499 timeout, the provider call's 4-minute limit). The provider request is stopped when the client goes away. The charge is made before the reply's last byte, because a function on Vercel may be stopped once it has answered. Only a request that never connected, or that the provider refused before any model ran (400, 401, 402, 403 or 429), costs nothing; the service then tries the next provider in the same request.
- **Reservations survive a restart.** Running reservations are kept in the database, and removing a reservation and charging it happen in one transaction. When the service starts, any reservation left by a stopped instance is charged in full. The service runs as a single instance.

What could still exceed it: a provider billing more than the snapshot's price (a price rise not yet in the snapshot), or an image counted at more than 2,500 tokens. A rising overage total in the usage report means the snapshot needs refreshing.

The tests in `services/cloud/test/pace.test.mjs` and `bound.test.mjs` check this with a user who never stops, over every 31-day window, and against a provider and callers that misbehave: clients that go away before and after the answer starts, a provider that fails mid-stream or reports more than the reservation, every widening field, a message disguised as an image, forty requests at once, and a restart with a request in flight.

### Expected case

A usual Premium user, fast first: on each of 22 workdays, 10 Agent tasks and 40 dictations polished by Flow. Each task is one planning turn that asks the strong tier and 6 steps on the fast tier, and one task in 4 asks the strong tier once more after two failed steps; dictations use the fast tier. So about 11 percent of all requests ask for the strong tier (17 percent of an Agent task's requests). Token shapes (estimates): an Agent step sends 3,000 stable tokens (rules and tools), a screenshot (about 1,600 tokens) and 400 tokens more history per step, and gets 300 back; a planning turn has the same shape; a polish sends 900 stable and 150 new tokens and gets 120 back.

| | Model cost | With the provider's fee | Requests on the strongest model | Paced | Left for the business (usual card) |
|---|---|---|---|---|---|
| Without caching | $4.62 | $4.88 | 11% | none | $5.74 |
| With caching | $3.92 | $4.13 | 11% | none | $6.49 |

Both stay under the worst case, and a usual month is never paced: every request the app asks for on the strong tier is served by it. With a usual card, $12.00 - $0.85 - $0.53 leaves $10.62, and the business keeps what the models do not use.

## Prompt caching

The plan's per-day numbers assume no caching. Reason: the promise has to hold when a cache misses (the first step of a task, after five idle minutes, after a model change), and the worst case never depends on caching anyway, because the bucket counts real cost.

Caching still matters a great deal, and the service is built for it:

- Through OpenRouter the service forwards the allowed fields of Flow's request as sent. It sets only the model name, the output cap and the usage flag, adds no text, and keeps the order and bytes of messages, tools and tool_choice. `cache_control` passes through on the way in; `cached_tokens` and `cache_write_tokens` pass through in the usage on the way out.
- To Anthropic directly the request goes in Anthropic's own format (the Messages API), with the same cache markers where Flow set them, because Anthropic's OpenAI-compatible endpoint does not cache prompts. To OpenAI it goes in OpenAI's Responses API, without the cache markers (OpenAI caches by itself) and with storing turned off (`store: false`). Either way the answer comes back in the format Flow sent, with the cache counts in the usage.
- Metering charges cached input at the cache-read price, cache writes at the write price, and the rest at the normal price. A well-cached Agent step costs about a third of an uncached one on Claude Sonnet 5.5 (cache reads are 0.05x the input price there), so the bucket lasts about three times as long.
- Every Premium model caches prompts (Anthropic from 512 tokens, OpenAI from 1,024). The app keeps the step-by-step work of a task on the fast tier, so its cache stays warm; a plan or an escalation asks the strong tier, whose cache holds the plans.

## Free

Free is not limited by FlowShip: it uses your own key, from any provider, at that provider's prices. No account is needed. Dictation runs on your Mac on both plans.
