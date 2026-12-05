// The site calls the service from a visitor's browser, on another origin. Each
// route it calls with fetch answers an allowed Origin with CORS headers (and
// allows credentials, for the cookie), answers its preflight, and gives no
// CORS header to any other origin. The routes are read from the site's own
// code (apps/site/src/sections/pricing.tsx), not from a list kept here.
//   node --test services/cloud/test/browser.test.mjs

import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { startAll } from './fakes.mjs';
import { REPO } from '../src/pricing.mjs';
import { BROWSER_ROUTES } from '../src/app.mjs';

const SITE = 'http://localhost:4321';
const PREVIEW = 'http://localhost:1420';
const OTHER = 'https://evil.example';

/**
 * The routes the site fetches: `fetch(`${CLOUD}/path`, options)` directly, and
 * through its `post(path)` helper (`fetch(`${CLOUD}${path}`, options)`), which
 * the Premium card's buttons call as `onPost(path)`. A page
 * the browser opens (`window.location.assign`) is not a fetch and needs no CORS.
 */
export function siteRoutes(source) {
  const out = [];
  const methodOf = (options = '') => /method:\s*'(\w+)'/.exec(options)?.[1] ?? 'GET';
  const cookieOf = (options = '') => /credentials:\s*'include'/.test(options);
  // The options are read to the end of their line (they may hold nested braces).
  for (const m of source.matchAll(/fetch\(`\$\{CLOUD\}(\/[^`?$]*)`([^\n]*)/g)) out.push({ route: `${methodOf(m[2])} ${m[1]}`, cookie: cookieOf(m[2]) });
  const helper = /fetch\(`\$\{CLOUD\}\$\{path\}`([^\n]*)/.exec(source);
  // The helper is `post`, handed to the Premium card's buttons as `onPost`.
  if (helper) for (const m of source.matchAll(/\b(?:post|onPost)\('(\/[^']+)'\)/g)) out.push({ route: `${methodOf(helper[1])} ${m[1]}`, cookie: cookieOf(helper[1]) });
  return out;
}

const site = siteRoutes(readFileSync(join(REPO, 'apps', 'site', 'src', 'sections', 'pricing.tsx'), 'utf8'));

let env;
before(async () => {
  env = await startAll();
});
after(async () => env.close());

const call = (route, origin, extra = {}) => {
  const [method, path] = route.split(' ');
  return fetch(`${env.url}${path}`, { method, headers: { origin, ...(method === 'POST' ? { 'content-type': 'application/json' } : {}), ...extra }, body: method === 'POST' ? '{}' : undefined });
};

test('the site’s fetch calls are read from its code, and the service names each one a browser route', () => {
  const routes = site.map((r) => r.route);
  assert.ok(routes.includes('GET /health') && routes.includes('GET /account'), `read from the site: ${routes.join(', ')}`);
  assert.ok(routes.includes('POST /billing/checkout') && routes.includes('POST /billing/portal'), `and the purchases through post(): ${routes.join(', ')}`);
  assert.ok(site.filter((r) => r.route !== 'GET /health').every((r) => r.cookie), 'the account and the purchases send the cookie');
  for (const r of routes) assert.ok(BROWSER_ROUTES.has(r), `${r} is called by the site but gets no CORS headers`);
});

test('each browser route answers an allowed origin with CORS headers, also on an error, and another origin with none', async () => {
  for (const route of BROWSER_ROUTES) {
    for (const origin of [SITE, PREVIEW]) {
      const res = await call(route, origin);
      await res.arrayBuffer();
      assert.equal(res.headers.get('access-control-allow-origin'), origin, `${route} from ${origin} (status ${res.status})`);
      assert.equal(res.headers.get('access-control-allow-credentials'), 'true', `${route}: the cookie may be sent`);
      assert.match(res.headers.get('vary') ?? '', /Origin/);
    }
    const res = await call(route, OTHER);
    await res.arrayBuffer();
    assert.equal(res.headers.get('access-control-allow-origin'), null, `${route} from another origin`);
    assert.equal(res.headers.get('access-control-allow-credentials'), null);
  }
});

test('the preflight of each browser route is answered for an allowed origin only', async () => {
  for (const route of BROWSER_ROUTES) {
    const [method] = route.split(' ');
    const ask = (origin) => call(`OPTIONS ${route.split(' ')[1]}`, origin, { 'access-control-request-method': method, 'access-control-request-headers': 'content-type' });
    const ok = await ask(SITE);
    assert.equal(ok.status, 204, route);
    assert.equal(ok.headers.get('access-control-allow-origin'), SITE);
    assert.ok(ok.headers.get('access-control-allow-methods').split(/,\s*/).includes(method), `${route}: ${ok.headers.get('access-control-allow-methods')}`);
    assert.match(ok.headers.get('access-control-allow-headers'), /content-type/);
    assert.equal(ok.headers.get('access-control-allow-credentials'), 'true');
    const no = await ask(OTHER);
    assert.equal(no.headers.get('access-control-allow-origin'), null, `${route} preflight from another origin`);
  }
});

test('routes no browser fetches get no CORS headers, even from an allowed origin', async () => {
  for (const route of ['POST /stripe/webhook', 'POST /v1/chat/completions', 'GET /v1/models', 'POST /auth/app/exchange', 'GET /']) {
    const res = await call(route, SITE);
    await res.arrayBuffer();
    assert.equal(res.headers.get('access-control-allow-origin'), null, route);
    const pre = await call(`OPTIONS ${route.split(' ')[1]}`, SITE, { 'access-control-request-method': route.split(' ')[0] });
    await pre.arrayBuffer();
    assert.equal(pre.headers.get('access-control-allow-origin'), null, `${route} preflight`);
  }
});

test('the health answer the browser reads says only whether Premium can be bought, and which provider keys are not set (names only)', async () => {
  const res = await call('GET /health', SITE);
  // These tests set only OpenRouter's key: Premium runs on it, and the other two are named as missing.
  assert.deepEqual(await res.json(), { ok: true, premium: true, providersMissing: ['ANTHROPIC_KEY', 'OPENAI_KEY'] });
});
