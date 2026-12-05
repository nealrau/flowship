// Check 8.2: Google sign-in creates the account and a session (state, PKCE and
// ID token checks, against a local Google stand-in); checkout without an
// account is refused.
//   node --test services/cloud/test/auth.test.mjs

import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { generateKeyPairSync, sign } from 'node:crypto';
import { startAll, hop, appSignIn } from './fakes.mjs';
import { verifyIdToken, AuthError, challengeOf } from '../src/google.mjs';
import { openDb } from '../src/db.mjs';
import { chmodSync, existsSync, mkdirSync, mkdtempSync, rmSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

let env;
before(async () => {
  env = await startAll();
});
after(async () => env.close());

const accountCount = () => env.db.raw.prepare('SELECT COUNT(*) AS n FROM accounts').get().n;

test('the app signs in through the system browser and gets a session', async () => {
  const before = accountCount();
  const r = await appSignIn(env, { sub: '1111' });
  assert.ok(r.token, 'a session token');
  assert.equal(r.loop.origin, 'http://127.0.0.1:53682', 'the loopback redirect goes to 127.0.0.1 on the app port');
  assert.equal(r.loop.searchParams.get('state'), r.appState, 'the app gets its own state back');
  assert.equal(accountCount(), before + 1, 'the account was created');
  const account = await (await fetch(`${env.url}/account`, { headers: { authorization: `Bearer ${r.token}` } })).json();
  assert.deepEqual({ signedIn: account.signedIn, plan: account.plan }, { signedIn: true, plan: 'free' });
  // Google got the PKCE verifier and the exact redirect address.
  const last = env.google.tokenRequests.at(-1);
  assert.equal(last.grant_type, 'authorization_code');
  assert.equal(last.code_verifier, '(set)');
  assert.equal(last.redirect_uri, `${env.url}/auth/google/callback`);
});

test('signing in again with the same Google account finds the same account', async () => {
  await appSignIn(env, { sub: '2222' });
  const n = accountCount();
  const again = await appSignIn(env, { sub: '2222' });
  assert.ok(again.token);
  assert.equal(accountCount(), n);
});

test('no personal data is stored: no email, no name, and the Google id only as a keyed hash', async () => {
  await appSignIn(env, { sub: '3333' });
  const columns = env.db.raw.prepare('PRAGMA table_info(accounts)').all().map((c) => c.name);
  assert.ok(!columns.some((c) => /email|name/.test(c)), `columns: ${columns}`);
  const rows = env.db.raw.prepare('SELECT * FROM accounts').all();
  const dump = JSON.stringify(rows);
  assert.ok(!dump.includes('3333') && !dump.includes('never-stored'), 'neither the Google id nor the email is stored');
  assert.ok(rows.every((r) => /^[0-9a-f]{64}$/.test(r.subject_hash)));
});

test('the state must match the browser that started the sign-in, and works once', async () => {
  const jar = new Map();
  const start = await hop(`${env.url}/auth/google/start?client=site`, jar);
  assert.equal(start.status, 302);
  assert.ok(jar.has('fs_oauth'), 'the start sets a state cookie');
  const consent = await hop(start.location, jar);
  // Another browser (no state cookie) cannot finish this sign-in.
  const stranger = await hop(consent.location, new Map());
  assert.match(stranger.location, /signin=failed/);
  // The state was used up by that attempt, so the real browser must start again.
  const replay = await hop(consent.location, jar);
  assert.match(replay.location, /signin=failed/);
});

test('a callback with an unknown state is refused', async () => {
  const res = await hop(`${env.url}/auth/google/callback?code=x&state=made-up-state`, new Map([['fs_oauth', 'made-up-state']]));
  assert.match(res.location, /signin=failed/);
});

test('the site signs in with a session cookie', async () => {
  const jar = new Map();
  const start = await hop(`${env.url}/auth/google/start?client=site`, jar);
  const consent = await hop(start.location, jar);
  const back = await hop(consent.location, jar);
  assert.equal(back.location, 'http://localhost:4321/?signin=ok#pricing');
  assert.ok(jar.has('fs_session'));
  assert.ok(!jar.has('fs_oauth'), 'the state cookie is cleared');
  const account = await (await fetch(`${env.url}/account`, { headers: { cookie: `fs_session=${jar.get('fs_session')}` } })).json();
  assert.equal(account.signedIn, true);
});

for (const [label, tamper] of [
  ['another app (audience)', { aud: 'someone-else.apps.googleusercontent.com' }],
  ['another issuer', { iss: 'https://evil.example' }],
  ['an expired token', { expired: true }],
  ['a bad signature', { badSignature: true }],
  ['a different nonce', { nonce: 'not-this-sign-in' }],
]) {
  test(`an ID token from ${label} is refused and creates no account`, async () => {
    const n = accountCount();
    env.google.tamper = tamper;
    try {
      const r = await appSignIn(env, { sub: `tamper-${label}` });
      assert.equal(r.error, 'token');
      assert.equal(r.token, undefined);
    } finally {
      env.google.tamper = {};
    }
    assert.equal(accountCount(), n);
  });
}

test('the app code needs the PKCE verifier and works once', async () => {
  const r = await appSignIn(env, { sub: '4444' });
  const again = await fetch(`${env.url}/auth/app/exchange`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ code: r.code, verifier: r.verifier }) });
  assert.equal(again.status, 400, 'a used code is refused');

  // A fresh sign-in, exchanged with the wrong verifier.
  env.google.nextSub = '4444';
  const challenge = challengeOf('right-verifier'.padEnd(64, 'y'));
  const jar = new Map();
  const start = await hop(`${env.url}/auth/google/start?client=app&port=53682&state=appstate-abcdefghijklmnop&challenge=${challenge}`, jar);
  const consent = await hop(start.location, jar);
  const back = new URL((await hop(consent.location, jar)).location);
  const wrong = await fetch(`${env.url}/auth/app/exchange`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ code: back.searchParams.get('code'), verifier: 'wrong-verifier'.padEnd(64, 'y') }) });
  assert.equal(wrong.status, 400);
});

test('the app must send a sound port, state and challenge', async () => {
  for (const q of ['port=80&state=appstate-abcdefghijklmnop&challenge=' + 'a'.repeat(43), 'port=53682&state=short&challenge=' + 'a'.repeat(43), 'port=53682&state=appstate-abcdefghijklmnop&challenge=bad']) {
    const res = await fetch(`${env.url}/auth/google/start?client=app&${q}`, { redirect: 'manual' });
    assert.equal(res.status, 400, q);
  }
});

test('checkout without an account is refused', async () => {
  const res = await fetch(`${env.url}/billing/checkout`, { method: 'POST', headers: { origin: 'http://localhost:4321' } });
  assert.equal(res.status, 401);
  assert.equal((await res.json()).error.code, 'sign_in_required');
  const bogus = await fetch(`${env.url}/billing/checkout`, { method: 'POST', headers: { authorization: 'Bearer not-a-session' } });
  assert.equal(bogus.status, 401);
  assert.equal(env.stripe.requests.filter((r) => r.path === '/v1/checkout/sessions').length, 0, 'Stripe was never asked');
});

test('a cookie session cannot be used from another site', async () => {
  const jar = new Map();
  const start = await hop(`${env.url}/auth/google/start?client=site`, jar);
  await hop((await hop(start.location, jar)).location, jar);
  const res = await fetch(`${env.url}/billing/checkout`, { method: 'POST', headers: { cookie: `fs_session=${jar.get('fs_session')}`, origin: 'https://evil.example' } });
  assert.equal(res.status, 403);
});

test('sign-out ends the session', async () => {
  const r = await appSignIn(env, { sub: '5555' });
  await fetch(`${env.url}/auth/logout`, { method: 'POST', headers: { authorization: `Bearer ${r.token}` } });
  const account = await (await fetch(`${env.url}/account`, { headers: { authorization: `Bearer ${r.token}` } })).json();
  assert.equal(account.signedIn, false);
});

test('verifyIdToken checks every claim (unit)', async () => {
  const { privateKey, publicKey } = generateKeyPairSync('rsa', { modulusLength: 2048 });
  const now = Date.UTC(2026, 11, 4);
  const make = (claims, header = { alg: 'RS256', kid: 'k' }) => {
    const data = `${Buffer.from(JSON.stringify(header)).toString('base64url')}.${Buffer.from(JSON.stringify(claims)).toString('base64url')}`;
    return `${data}.${sign('RSA-SHA256', Buffer.from(data), privateKey).toString('base64url')}`;
  };
  const t = Math.floor(now / 1000);
  const good = { iss: 'https://accounts.google.com', aud: 'me', sub: '1', iat: t, exp: t + 600, nonce: 'n' };
  const opts = { clientId: 'me', issuers: ['https://accounts.google.com'], keyFor: async () => publicKey, nonce: 'n', now };
  assert.equal((await verifyIdToken(make(good), opts)).sub, '1');
  await assert.rejects(verifyIdToken(make(good, { alg: 'none', kid: 'k' }), opts), AuthError);
  await assert.rejects(verifyIdToken(make({ ...good, iat: t + 3600 }), opts), /not valid yet/);
  await assert.rejects(verifyIdToken(make({ ...good, aud: ['me', 'other'] }), opts), /another app/);
  await assert.rejects(verifyIdToken('a.b', opts), /malformed/);
});

test('sign-in is refused with a plain message when Google is not set up', async () => {
  const bare = await startAll({ GOOGLE_CLIENT_ID: '', SESSION_SECRET: '' });
  try {
    const res = await fetch(`${bare.url}/auth/google/start?client=site`, { redirect: 'manual' });
    assert.equal(res.status, 503);
    assert.match(await res.text(), /GOOGLE_CLIENT_ID/);
  } finally {
    await bare.close();
  }
});

test('malformed requests get a 400, never a crash', async () => {
  const bad = await fetch(`${env.url}/auth/app/exchange`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: '{"code": ' });
  assert.equal(bad.status, 400);
  const list = await fetch(`${env.url}/auth/app/exchange`, { method: 'POST', body: '[1,2]' });
  assert.equal(list.status, 400);
  const cookie = await fetch(`${env.url}/account`, { headers: { cookie: 'fs_session=%E0%A4%A' } });
  assert.equal(cookie.status, 200);
  assert.equal((await cookie.json()).signedIn, false);
});

test('sign-in starts, new accounts and checkouts are limited', async () => {
  const limited = await startAll({ LIMIT_SIGN_IN_STARTS: '3', LIMIT_NEW_ACCOUNTS: '2', LIMIT_CHECKOUTS: '2' });
  try {
    const starts = [];
    for (let i = 0; i < 4; i++) starts.push((await fetch(`${limited.url}/auth/google/start?client=site`, { redirect: 'manual' })).status);
    assert.deepEqual(starts, [302, 302, 302, 429]);
    limited.config.limits.signInStarts = 1000;
    assert.ok((await appSignIn(limited, { sub: 'n1' })).token);
    assert.ok((await appSignIn(limited, { sub: 'n2' })).token);
    assert.equal((await appSignIn(limited, { sub: 'n3' })).error, 'busy', 'a third new account from one address within the hour waits');
    const { token } = await appSignIn(limited, { sub: 'n2' });
    assert.ok(token, 'signing in to an existing account still works');
    const tries = [];
    for (let i = 0; i < 3; i++) tries.push((await fetch(`${limited.url}/billing/checkout`, { method: 'POST', headers: { authorization: `Bearer ${token}` } })).status);
    assert.equal(tries[2], 429);
  } finally {
    await limited.close();
  }
});

test('the database file is readable by its owner only', () => {
  const root = mkdtempSync(join(tmpdir(), 'flowship-db-'));
  try {
    const path = join(root, 'data', 'cloud.sqlite');
    openDb(path).close();
    assert.equal(statSync(path).mode & 0o777, 0o600);
    assert.equal(statSync(join(root, 'data')).mode & 0o777, 0o700);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test('an existing database folder and its -wal and -shm files are tightened on every start', () => {
  const root = mkdtempSync(join(tmpdir(), 'flowship-db-'));
  try {
    const dir = join(root, 'data');
    const path = join(dir, 'cloud.sqlite');
    mkdirSync(dir, { mode: 0o755 });
    chmodSync(dir, 0o755);
    const first = openDb(path);
    first.close();
    for (const f of [path, `${path}-wal`, `${path}-shm`]) if (existsSync(f)) chmodSync(f, 0o644);
    chmodSync(dir, 0o755);
    const db = openDb(path);
    db.setBucket('a', 1, 1); // a write, so SQLite keeps its -wal and -shm files open
    assert.equal(statSync(dir).mode & 0o777, 0o700, 'folder');
    for (const f of [path, `${path}-wal`, `${path}-shm`]) if (existsSync(f)) assert.equal(statSync(f).mode & 0o777, 0o600, f);
    assert.ok(existsSync(`${path}-wal`), 'the -wal file exists and was checked');
    db.close();
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test('behind a proxy, limits count the address the proxy appended, not one the caller wrote', async () => {
  const proxied = await startAll({ TRUST_PROXY: '1', LIMIT_SIGN_IN_STARTS: '3' });
  try {
    const start = (xff) => fetch(`${proxied.url}/auth/google/start?client=site`, { redirect: 'manual', headers: { 'x-forwarded-for': xff } }).then((r) => r.status);
    // One caller rotating the part it controls is still one caller.
    const rotating = [];
    for (let i = 0; i < 4; i++) rotating.push(await start(`198.51.100.${i}, 203.0.113.7`));
    assert.deepEqual(rotating, [302, 302, 302, 429]);
    // Writing a victim's address in front locks nobody else out.
    for (let i = 0; i < 4; i++) await start('192.0.2.50, 203.0.113.8');
    assert.equal(await start('192.0.2.50'), 302, 'the victim, whose real address the proxy appended, can still sign in');
  } finally {
    await proxied.close();
  }
  const two = await startAll({ TRUST_PROXY: '2', LIMIT_SIGN_IN_STARTS: '1' });
  try {
    const start = (xff) => fetch(`${two.url}/auth/google/start?client=site`, { redirect: 'manual', headers: { 'x-forwarded-for': xff } }).then((r) => r.status);
    assert.equal(await start('1.1.1.1, 203.0.113.9, 10.0.0.1'), 302);
    assert.equal(await start('2.2.2.2, 203.0.113.9, 10.0.0.2'), 429, 'with two proxies, the second entry from the end is the client');
  } finally {
    await two.close();
  }
});
