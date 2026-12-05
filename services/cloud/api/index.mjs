// The FlowShip cloud service on Vercel: one Node function that answers every
// path (vercel.json rewrites them all here). The service is built once per
// instance and reused; the storage is the remote store (Vercel has no disk).
// The project sets NODEJS_HELPERS=0, so req and res are Node's own: the
// service reads every body itself (the Stripe webhook needs its raw bytes)
// and streams model output as it comes.
// A start that fails answers 500 with one plain line and logs the reason,
// never a value. A failure is not kept: the next request after START_RETRY_MS
// tries again (a brief storage outage at a cold start does not break the
// instance for its whole life), and a broken setting is tried at most that
// often. On this Mac, src/server.mjs runs the same service.

import { loadConfig, missingSettings } from '../src/config.mjs';
import { loadSnapshot } from '../src/meter.mjs';
import { createService } from '../src/app.mjs';
import { openStore } from '../src/store.mjs';

/** The least time between two tries to start the service after one failed. */
export const START_RETRY_MS = 5000;

/** Why the service could not start, in words that hold no value of any setting. */
function reason(error) {
  const message = String(error?.message ?? '');
  // The refusals (config.mjs), the start checks below and the names check (models.mjs) name settings, never their values.
  if (/^(Refused to start|The service needs|The Premium models set here)/.test(message)) return message;
  return `${error?.name ?? 'Error'} while starting`;
}

/**
 * The function for `env`. Tests pass their own settings and stand-ins
 * (`fetch`, `now`, `sleep`, `stripeApi`); Vercel uses the default export.
 * `handler.service` is the built service, once it is.
 */
export function createHandler(env = process.env, { log = (line) => console.log(line), fetch: fetchImpl = fetch, now, sleep, stripeApi } = {}) {
  const clock = now ?? (() => Date.now());
  let started = null;
  let failedAt = -Infinity;
  const build = async () => {
    const config = loadConfig(env);
    if (config.vercel && !config.storage.remote) {
      const storage = missingSettings(config).find((m) => m.feature === 'Storage');
      throw new Error(`The service needs the remote store on Vercel: set ${storage.missing.join(', ')}.`);
    }
    const snapshot = loadSnapshot(config.pricingSnapshot);
    const store = await openStore(config, { fetch: fetchImpl });
    const service = createService({ config, store, snapshot, log, fetch: fetchImpl, stripeApi, ...(now ? { now } : {}), ...(sleep ? { sleep } : {}) });
    await service.ready;
    return service;
  };
  /** One try to start; a failure is logged once and forgotten, so a later request can try again. */
  const start = () => {
    const attempt = build();
    started = attempt;
    handler.service = attempt;
    attempt.catch((error) => {
      if (started === attempt) started = null;
      failedAt = clock();
      log(`the service could not start: ${reason(error)}`);
    });
    return attempt;
  };
  const handler = async (req, res) => {
    const attempt = started ?? (clock() - failedAt >= START_RETRY_MS ? start() : null);
    let service = null;
    if (attempt) service = await attempt.catch(() => null);
    if (!service) {
      res.writeHead(500, { 'content-type': 'text/plain; charset=utf-8', 'cache-control': 'no-store' });
      res.end('The FlowShip service could not start. Its log says why.\n');
      return;
    }
    return service.handler(req, res);
  };
  return handler;
}

export default createHandler();
