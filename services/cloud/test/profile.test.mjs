// The profile of an account (release 0.2.0): Google sign-in asks for openid
// and profile; the account keeps the username the person chose and the
// address of their Google picture, never the email or the name; the photo is
// fetched from Google when shown (a local stand-in here) and never stored.
//   node --test services/cloud/test/profile.test.mjs

import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { GOOGLE_PHOTO, PHOTO_BYTES, appSignIn, authed, hop, roleOps, startAll } from './fakes.mjs';
import { candidates, fetchPhoto, isGooglePhoto, keptPicture, normalUsername, refusedUsername, suggestionFrom, PHOTO_MAX_BYTES } from '../src/profile.mjs';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const sqlDir = join(dirname(fileURLToPath(import.meta.url)), '..', 'sql');

let env;
before(async () => {
  env = await startAll();
});
after(async () => env.close());

const account = async (token) => (await fetch(`${env.url}/account`, { headers: authed(token) })).json();
const rename = (token, username, extra = {}) => fetch(`${env.url}/account/username`, { method: 'POST', headers: { ...authed(token), ...extra }, body: JSON.stringify({ username }) });
const rowOf = (id) => env.db.raw.prepare('SELECT * FROM accounts WHERE id = ?').get(id);

test('sign-in asks Google for openid and profile only: never email', async () => {
  const start = await hop(`${env.url}/auth/google/start?client=site`, new Map());
  const scope = new URL(start.location).searchParams.get('scope');
  assert.equal(scope, 'openid profile');
});

test('a new account gets a username from the Google name and the picture address; no email and no name are kept', async () => {
  env.google.name = 'Zoë Quill-Writer';
  const { token } = await appSignIn(env, { sub: 'p-100' });
  const a = await account(token);
  assert.equal(a.username, 'zoequillwriter');
  assert.equal(a.hasPhoto, true);
  const row = rowOf(a.account);
  assert.equal(row.handle, 'zoequillwriter');
  assert.equal(row.picture_url, GOOGLE_PHOTO);
  const dump = JSON.stringify(env.db.raw.prepare('SELECT * FROM accounts').all());
  assert.ok(!dump.includes('Zoë') && !dump.includes('Quill-Writer') && !dump.includes('never-stored'), 'neither the name nor the email');
  const columns = env.db.raw.prepare('PRAGMA table_info(accounts)').all().map((c) => c.name);
  assert.ok(!columns.some((c) => /email|name/.test(c)), `columns: ${columns}`);
});

test('the same Google name twice: the second account gets digits added', async () => {
  env.google.name = 'Robin Moss';
  const first = await account((await appSignIn(env, { sub: 'p-201' })).token);
  const second = await account((await appSignIn(env, { sub: 'p-202' })).token);
  assert.equal(first.username, 'robinmoss');
  assert.match(second.username, /^robinmoss\d{1,5}$/);
});

test('signing in again keeps the chosen username and takes the picture Google has now', async () => {
  env.google.name = 'Kit Lane';
  const { token } = await appSignIn(env, { sub: 'p-300' });
  assert.equal((await rename(token, 'kit_writes')).status, 200);
  env.google.name = 'Someone Else';
  env.google.picture = null; // the photo was removed at Google
  const again = await appSignIn(env, { sub: 'p-300' });
  const a = await account(again.token);
  assert.equal(a.username, 'kit_writes');
  assert.equal(a.hasPhoto, false);
  env.google.picture = GOOGLE_PHOTO;
  env.google.name = 'Never Stored';
});

test('a picture that is not an https address on googleusercontent.com is dropped', async () => {
  for (const [i, picture] of ['https://evil.example/a.png', 'http://lh3.googleusercontent.com/a/x', 'https://googleusercontent.com.evil.example/a', 'https://user:pw@lh3.googleusercontent.com/a', 'javascript:alert(1)'].entries()) {
    env.google.picture = picture;
    const a = await account((await appSignIn(env, { sub: `p-40${i}` })).token);
    assert.equal(a.hasPhoto, false, picture);
    assert.equal(rowOf(a.account).picture_url, null, picture);
  }
  env.google.picture = GOOGLE_PHOTO;
});

test('the username can be changed: checked, unique without regard to case, plain sentences', async () => {
  env.google.name = 'Ada Park';
  const a = (await appSignIn(env, { sub: 'p-501' })).token;
  const b = (await appSignIn(env, { sub: 'p-502' })).token;
  let res = await rename(a, '@Ada_Writes');
  assert.equal(res.status, 200);
  assert.deepEqual(await res.json(), { username: 'ada_writes' });
  assert.equal((await account(a)).username, 'ada_writes');
  res = await rename(b, 'ADA_WRITES');
  assert.equal(res.status, 409);
  assert.equal((await res.json()).error.message, 'That name is taken. Try another.');
  for (const bad of ['ab', 'a'.repeat(21), 'no spaces', 'dash-name', '']) {
    res = await rename(b, bad);
    assert.equal(res.status, 400, bad);
    assert.equal((await res.json()).error.message, 'Use 3 to 20 letters, digits or underscores.');
  }
  for (const reserved of ['admin', 'Flowship', 'flowship_team', 'support', 'premium', 'flow']) {
    res = await rename(b, reserved);
    assert.equal(res.status, 400, reserved);
    assert.equal((await res.json()).error.message, 'That name is reserved. Try another.');
  }
  // Its own name again is fine.
  assert.equal((await rename(a, 'ada_writes')).status, 200);
  res = await fetch(`${env.url}/account/username`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: '{"username":"nobody_here"}' });
  assert.equal(res.status, 401);
});

test('a cookie session may change the username only from the site', async () => {
  const jar = new Map();
  const start = await hop(`${env.url}/auth/google/start?client=site`, jar);
  const consent = await hop(start.location, jar);
  await hop(consent.location, jar);
  const cookie = `fs_session=${jar.get('fs_session')}`;
  const elsewhere = await fetch(`${env.url}/account/username`, { method: 'POST', headers: { cookie, origin: 'https://evil.example', 'content-type': 'application/json' }, body: '{"username":"from_elsewhere"}' });
  assert.equal(elsewhere.status, 403);
  const site = await fetch(`${env.url}/account/username`, { method: 'POST', headers: { cookie, origin: 'http://localhost:4321', 'content-type': 'application/json' }, body: '{"username":"from_the_site"}' });
  assert.equal(site.status, 200);
});

test('the photo: fetched from the Google address when asked, passed on privately, never stored', async () => {
  const { token } = await appSignIn(env, { sub: 'p-600' });
  const before = env.photos.asked.length;
  const res = await fetch(`${env.url}/account/photo`, { headers: authed(token) });
  assert.equal(res.status, 200);
  assert.equal(res.headers.get('content-type'), 'image/png');
  assert.match(res.headers.get('cache-control'), /^private/);
  assert.deepEqual(Buffer.from(await res.arrayBuffer()), PHOTO_BYTES);
  assert.deepEqual(env.photos.asked.slice(before), [{ url: GOOGLE_PHOTO, redirect: 'manual' }]);
  const dump = JSON.stringify(env.db.raw.prepare('SELECT * FROM accounts').all());
  assert.ok(!dump.includes(PHOTO_BYTES.toString('base64')), 'the bytes are not stored');
  assert.equal((await fetch(`${env.url}/account/photo`)).status, 401, 'signed out');
});

test('the photo from the site gets the CORS rule and the cookie', async () => {
  const jar = new Map();
  const start = await hop(`${env.url}/auth/google/start?client=site`, jar);
  await hop(await hop(start.location, jar).then((c) => c.location), jar);
  const res = await fetch(`${env.url}/account/photo`, { headers: { cookie: `fs_session=${jar.get('fs_session')}`, origin: 'http://localhost:4321' } });
  assert.equal(res.status, 200);
  assert.equal(res.headers.get('access-control-allow-origin'), 'http://localhost:4321');
  assert.equal(res.headers.get('access-control-allow-credentials'), 'true');
});

test('no photo: 204; and Google answering oddly gives 204 too', async () => {
  env.google.picture = null;
  const none = (await appSignIn(env, { sub: 'p-700' })).token;
  env.google.picture = GOOGLE_PHOTO;
  assert.equal((await fetch(`${env.url}/account/photo`, { headers: authed(none) })).status, 204);
  const odd = 'https://lh3.googleusercontent.com/a/odd';
  env.google.picture = odd;
  const token = (await appSignIn(env, { sub: 'p-701' })).token;
  env.google.picture = GOOGLE_PHOTO;
  for (const answer of [
    { status: 200, type: 'text/html', bytes: Buffer.from('<html>') },
    { status: 200, type: 'image/png', bytes: Buffer.alloc(PHOTO_MAX_BYTES + 1) },
    { status: 302, location: 'https://evil.example/photo.png' },
    { status: 500 },
  ]) {
    env.photos.photos.set(odd, answer);
    const res = await fetch(`${env.url}/account/photo`, { headers: authed(token) });
    await res.arrayBuffer();
    assert.equal(res.status, 204, JSON.stringify({ ...answer, bytes: answer.bytes?.length }));
  }
  assert.ok(env.photos.asked.every((a) => new URL(a.url).hostname.endsWith('.googleusercontent.com')), 'only Google photo addresses were asked for');
});

test('the photo fetch follows a redirect only to another Google photo address', async () => {
  const photos = new Map([
    ['https://lh3.googleusercontent.com/a/one', { status: 302, location: 'https://lh4.googleusercontent.com/a/two' }],
    ['https://lh4.googleusercontent.com/a/two', { status: 200, type: 'image/jpeg', bytes: Buffer.from([1, 2, 3]) }],
  ]);
  const asked = [];
  const fake = async (url) => {
    asked.push(url);
    const p = photos.get(url);
    return new Response(p.status === 200 ? p.bytes : null, { status: p.status, headers: { 'content-type': p.type ?? 'text/plain', ...(p.location ? { location: p.location } : {}) } });
  };
  const got = await fetchPhoto('https://lh3.googleusercontent.com/a/one', fake);
  assert.deepEqual({ type: got.type, bytes: [...got.bytes] }, { type: 'image/jpeg', bytes: [1, 2, 3] });
  assert.equal(await fetchPhoto('https://evil.example/a.png', fake), null);
  assert.equal(asked.length, 2);
});

test('the username rules as pure functions', () => {
  assert.equal(normalUsername(' @Sam_Writes '), 'sam_writes');
  assert.equal(normalUsername('sa'), null);
  assert.equal(normalUsername('s'.repeat(21)), null);
  assert.equal(normalUsername('sám'), null);
  assert.equal(refusedUsername('admin'), 'reserved');
  assert.equal(refusedUsername('flowshipfan'), 'reserved');
  assert.equal(refusedUsername('flowfan'), null);
  assert.equal(suggestionFrom('José María'), 'josemaria');
  assert.equal(suggestionFrom('王'), 'user');
  assert.equal(suggestionFrom('Support'), 'user');
  assert.equal(suggestionFrom(undefined), 'user');
  assert.equal(suggestionFrom('A Very Long Name Indeed Here'), 'averylongnamein');
  const list = candidates('averylongnamein', () => 0.99999);
  assert.equal(list[0], 'averylongnamein');
  assert.ok(list.every((n) => /^[a-z0-9_]{3,20}$/.test(n)));
  assert.ok(isGooglePhoto('https://lh3.googleusercontent.com/a/x=s96-c'));
  assert.ok(!isGooglePhoto('https://lh3.googleusercontent.com:8443/a/x'));
  assert.equal(keptPicture('https://LH3.googleusercontent.com/a/x'), 'https://lh3.googleusercontent.com/a/x');
});

test('003_profiles.sql gives the service the profile ops and keeps every op 001 gave each role', () => {
  const body = (file) => /create or replace function flowship\.role_ops[\s\S]*?\$\$([\s\S]*?)\$\$/.exec(readFileSync(join(sqlDir, file), 'utf8'))[1];
  const parse = (text) => Object.fromEntries([...text.matchAll(/when '(\w+)' then array\[([^\]]*)\]/g)].map((m) => [m[1], [...m[2].matchAll(/'([a-z_]+)'/g)].map((x) => x[1])]));
  const first = parse(body('001_storage.sql'));
  const now = roleOps();
  for (const role of Object.keys(first)) for (const op of first[role]) assert.ok(now[role].includes(op), `${role} keeps ${op}`);
  assert.ok(now.service.includes('set_handle') && now.service.includes('set_picture'));
  assert.ok(!now.owner.includes('set_handle') && !now.owner.includes('set_picture'), 'the owner cannot change profiles');
  const sql = readFileSync(join(sqlDir, '003_profiles.sql'), 'utf8');
  assert.match(sql, /create unique index if not exists accounts_handle on flowship\.accounts \(lower\(handle\)\)/);
  assert.ok(!/email/i.test(sql.replace(/no email/gi, '')), 'no email column');
});

test('through the database door: sign-in, the profile and a rename use only the service’s ops', async () => {
  const remote = await startAll({}, { storage: 'remote' });
  try {
    remote.google.name = 'Door Person';
    const { token } = await appSignIn(remote, { sub: 'p-800' });
    const a = await (await fetch(`${remote.url}/account`, { headers: authed(token) })).json();
    assert.equal(a.username, 'doorperson');
    assert.equal(a.hasPhoto, true);
    const res = await fetch(`${remote.url}/account/username`, { method: 'POST', headers: authed(token), body: '{"username":"door_writes"}' });
    assert.equal(res.status, 200);
    assert.equal((await fetch(`${remote.url}/account/photo`, { headers: authed(token) })).status, 200);
    assert.ok(remote.door.calls.includes('set_handle') && remote.door.calls.includes('set_picture'));
    assert.deepEqual(remote.door.refused, []);
  } finally {
    await remote.close();
  }
});
