/*
 * Premium's names, from brand.json's "models" block (decisions L42 and L51),
 * the one place they are written: Flagship is the strong tier and Clipper the
 * fast one, each with every real model it can run on ("realModels") and the id
 * each provider is asked for, and "premiumRoute" names every way a request can
 * go, company by company, one route per provider.
 *
 * brand.json is read when first needed, not at import: without it only the
 * Premium model routes stop (they answer 503 models_not_configured and
 * /health says premium false); sign-in, the account and Stripe's events keep
 * working. A deployment whose files start at services/cloud carries a copy
 * as services/cloud/brand.json (made at deploy time, never edited by hand).
 */
import { existsSync, readFileSync } from 'node:fs';
import { PROVIDERS, configuredProviders } from './config.mjs';

export const BRAND_PLACES = [new URL('../brand.json', import.meta.url), new URL('../../../brand.json', import.meta.url)];

/** The one line the service says when the names do not match what it is set to send. */
export const MISMATCH_LINE = 'The Premium models set here are not the ones the app says it runs on. Change the provider settings or brand.json.';

/** The one line the service logs when brand.json is not there. */
export const MISSING_LINE = 'brand.json was not found next to the service (services/cloud/brand.json) or at the repository root, so the Premium models answer 503 until it is copied there.';

/** The settings that name each provider's models and address (config.mjs). */
export const MODEL_SETTINGS = { anthropic: 'ANTHROPIC_MODELS', openai: 'OPENAI_MODELS', openrouter: 'PREMIUM_MODELS' };
export const ADDRESS_SETTINGS = { anthropic: 'ANTHROPIC_BASE_URL', openai: 'OPENAI_BASE_URL', openrouter: 'OPENROUTER_BASE_URL' };

const text = (v) => typeof v === 'string' && v.length > 0;

/**
 * Premium's names from a brand.json "models" block, or null when it does not
 * name both tiers with their ids, real models and routes. `providers` holds,
 * per provider with a route: its two models (strongest first), the real
 * model names and makers, and its route.
 */
export function namesFrom(models) {
  const f = models?.flagship;
  const c = models?.clipper;
  const routes = models?.premiumRoute?.routes;
  const real = (m) => Array.isArray(m?.realModels) && m.realModels.length > 0 && m.realModels.every((r) => text(r?.runsOn) && text(r?.maker) && r.upstream && typeof r.upstream === 'object');
  const whole = (m) => m && text(m.id) && real(m);
  const routeOk = (r) => PROVIDERS.includes(r?.provider) && Array.isArray(r.route) && r.route.length >= 2 && r.route.every((s) => text(s?.company));
  if (!whole(f) || !whole(c) || !Array.isArray(routes) || !routes.length || !routes.every(routeOk)) return null;
  const providers = {};
  for (const r of routes) {
    const on = (m) => m.realModels.find((x) => text(x.upstream[r.provider]));
    const [s, q] = [on(f), on(c)];
    if (!s || !q) return null;
    providers[r.provider] = { models: [s.upstream[r.provider], q.upstream[r.provider]], runsOn: [s.runsOn, q.runsOn], makers: [s.maker, q.maker], route: r.route };
  }
  return { ids: Object.freeze({ strong: f.id, fast: c.id }), providers, routes };
}

/**
 * Reads brand.json from the first place that has it. Null, with `MISSING_LINE`
 * in the log, when none has it or it cannot be read; never throws.
 */
export function loadPremiumNames({ places = BRAND_PLACES, log = () => {} } = {}) {
  const place = places.find((p) => existsSync(p));
  if (!place) {
    log(MISSING_LINE);
    return null;
  }
  try {
    const names = namesFrom(JSON.parse(readFileSync(place, 'utf8')).models);
    if (!names) log('brand.json does not name both Premium models with their real models and routes, so the Premium models answer 503.');
    return names;
  } catch {
    log('brand.json could not be read, so the Premium models answer 503.');
    return null;
  }
}

let cached;
/** brand.json's Premium names for this process, read once on first use (null when missing). */
export function premiumNames(log) {
  if (cached === undefined) cached = loadPremiumNames({ log });
  return cached;
}

/** The ids the model list answers with, or null without brand.json. */
export function premiumIds() {
  return premiumNames()?.ids ?? null;
}

/** The route stop the service sends to for `provider`: the first after FlowShip's own that has a host. */
export function upstreamStop(names, provider) {
  return names.providers[provider]?.route.slice(1).find((s) => s.host) ?? null;
}

/**
 * How the service's settings differ from the names the app shows, for every
 * provider whose key is set: its models (strongest first) must be the ones
 * brand.json names for it, its address the route's host, and its route must
 * start at FlowShip and end at the models' maker. Empty when they agree.
 */
export function premiumMismatch(config, names) {
  const out = [];
  for (const p of configuredProviders(config)) {
    const named = names.providers[p];
    if (!named) {
      out.push(`brand.json names no route for ${p}, but its key is set`);
      continue;
    }
    const set = config.providers[p].models;
    if (set.length !== named.models.length || set.some((m, i) => m !== named.models[i])) out.push(`${MODEL_SETTINGS[p]} is ${set.join(', ')}; brand.json says ${named.models.join(', ')}`);
    let host = '';
    try {
      host = new URL(config.providers[p].baseUrl).host;
    } catch {
      host = config.providers[p].baseUrl;
    }
    const stop = upstreamStop(names, p);
    if (!stop) out.push(`brand.json's route for ${p} names no company with a host for the service to send to`);
    else if (stop.host !== host) out.push(`${ADDRESS_SETTINGS[p]} goes to ${host}; brand.json's route says ${stop.host} (${stop.company})`);
    if (named.route[0].company !== 'FlowShip') out.push(`brand.json's route for ${p} does not start at FlowShip's service`);
    const last = named.route.at(-1).company;
    if (named.makers.some((m) => m !== last)) out.push(`brand.json's route for ${p} ends at ${last}, not at the models' maker (${[...new Set(named.makers)].join(', ')})`);
  }
  return out;
}
