#!/usr/bin/env node
// Starts the FlowShip cloud service. Needs Node 22.13 or later (node:sqlite).
//   node --env-file-if-exists=.env services/cloud/src/server.mjs
// With no settings it still starts, on 127.0.0.1:8787, in Stripe test mode, and
// says what is missing. Stripe settings that must not run (config.mjs,
// stripeRefusal: a live key without everything live mode needs, STRIPE_LIVE=yes
// without a live key, a local webhook secret off this computer) stop it at once
// with one line that names what is missing, and exit code 1.

import { createServer } from 'node:http';
import { loadConfig, missingSettings } from './config.mjs';
import { openStore } from './store.mjs';
import { loadSnapshot } from './meter.mjs';
import { createService } from './app.mjs';

let config;
try {
  config = loadConfig();
} catch (error) {
  console.error(error.message);
  process.exit(1);
}

const snapshot = loadSnapshot(config.pricingSnapshot);
// The SQLite file on this Mac (or a host's disk); the remote store when its three settings are set.
const log = (line) => console.log(line);
const store = await openStore(config);
let service;
try {
  service = createService({ config, store, snapshot, log });
} catch (error) {
  // One plain line (for example the Premium names not matching PREMIUM_MODELS in live mode), never a stack trace.
  console.error(error.message);
  await store.close();
  process.exit(1);
}

const server = createServer(service.handler);
server.listen(config.port, config.host, () => {
  console.log(`FlowShip cloud service on http://${config.host}:${config.port} (Stripe ${config.stripe.mode} mode, ${store.kind === 'remote' ? 'the remote store' : 'the SQLite file'}).`);
  console.log(`Prices from the snapshot of ${snapshot.fetchedAt}.`);
  const missing = missingSettings(config);
  if (!missing.length) console.log('Everything is set.');
  else {
    console.log('Running without:');
    for (const m of missing) console.log(`- ${m.feature}: set ${m.missing.join(', ') || 'a valid value'}. ${m.why}`);
    console.log('See .env.example and docs/flow-upgrade/owner-steps-paid.md.');
  }
});

const stop = () => {
  server.close(() => {
    store.close().finally(() => process.exit(0));
  });
};
process.on('SIGINT', stop);
process.on('SIGTERM', stop);
