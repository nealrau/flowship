/*
 * Premium's names, from brand.json's "models" block (decisions L42 and L51),
 * the one place they are written: Flagship is the strong tier and Clipper the
 * fast one, each with the real model it runs on and the id the service asks
 * its upstream for, and "premiumRoute" names every company a request passes
 * through, in order.
 *
 * brand.json is read when first needed, not at import: without it only the
 * Premium model routes stop (they answer 503 models_not_configured and
 * /health says premium false); sign-in, the account and Stripe's events keep
 * working. A deployment whose files start at services/cloud carries a copy
 * as services/cloud/brand.json (made at deploy time, never edited by hand).
 */
import { existsSync, readFileSync } from 'node:fs';

export const BRAND_PLACES = [new URL('../brand.json', import.meta.url), new URL('../../../brand.json', import.meta.url)];

/** The one line the service says when the names do not match what it is set to send. */
export const MISMATCH_LINE = 'The Premium models set here are not the ones the app says it runs on. Change PREMIUM_MODELS or brand.json.';

/** The one line the service logs when brand.json is not there. */
export const MISSING_LINE = 'brand.json was not found next to the service (services/cloud/brand.json) or at the repository root, so the Premium models answer 503 until it is copied there.';

/**
 * Premium's names from a brand.json "models" block, or null when it does not
 * name both tiers with their ids, real models and route.
 */
export function namesFrom(models) {
  const f = models?.flagship;
  const c = models?.clipper;
  const route = models?.premiumRoute?.route;
  const whole = (m) => m && [m.id, m.runsOn, m.maker, m.upstream].every((v) => typeof v === 'string' && v);
  if (!whole(f) || !whole(c) || !Array.isArray(route) || route.length < 2 || !route.every((s) => typeof s?.company === 'string')) return null;
  return {
    ids: Object.freeze({ strong: f.id, fast: c.id }),
    upstream: [f.upstream, c.upstream],
    makers: [f.maker, c.maker],
    route,
  };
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
    if (!names) log('brand.json does not name both Premium models with their real models and route, so the Premium models answer 503.');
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

/** The route stop the service sends to: the first after FlowShip's own that has a host. */
export function upstreamStop(names) {
  return names.route.slice(1).find((s) => s.host) ?? null;
}

/**
 * How the service's settings differ from the names the app shows: the upstream
 * models (strongest first) must be the two tiers' upstream ids, the upstream
 * host the route's, the route must start at FlowShip and end at the models'
 * maker. Empty when they agree.
 */
export function premiumMismatch(config, names) {
  const out = [];
  const set = config.premium.models;
  if (set.length !== names.upstream.length || set.some((m, i) => m !== names.upstream[i])) {
    out.push(`PREMIUM_MODELS is ${set.join(', ')}; brand.json says ${names.upstream.join(', ')}`);
  }
  let host = '';
  try {
    host = new URL(config.upstream.baseUrl).host;
  } catch {
    host = config.upstream.baseUrl;
  }
  const stop = upstreamStop(names);
  if (!stop) out.push('brand.json\'s route names no company with a host for the service to send to');
  else if (stop.host !== host) out.push(`UPSTREAM_BASE_URL goes to ${host}; brand.json's route says ${stop.host} (${stop.company})`);
  if (names.route[0].company !== 'FlowShip') out.push('brand.json\'s route does not start at FlowShip\'s service');
  const last = names.route.at(-1).company;
  if (names.makers.some((m) => m !== last)) out.push(`brand.json's route ends at ${last}, not at the models' maker (${[...new Set(names.makers)].join(', ')})`);
  return out;
}
