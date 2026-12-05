// node --test scripts/verify-update-manifest.test.mjs   (also run by `pnpm check`)
// The signature, address and file-name checks of scripts/verify-update-manifest.mjs, with key pairs made here in the
// test (never a real key).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createHash, generateKeyPairSync, randomBytes, sign } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { appReads, expectedUrl, problemsWithArchive, problemsWithEntries, problemsWithSignedBytes, problemsWithWindows, strictBase64 } from './verify-update-manifest.mjs';

const script = join(dirname(fileURLToPath(import.meta.url)), 'verify-update-manifest.mjs');
const b64 = (data) => Buffer.from(data).toString('base64');

/** A minisign key pair, in the base64 forms the config and the manifest hold. */
function makeKey() {
  const { publicKey, privateKey } = generateKeyPairSync('ed25519');
  const id = randomBytes(8);
  const raw = publicKey.export({ format: 'der', type: 'spki' }).subarray(-32);
  const pubkey = b64(`untrusted comment: minisign public key\n${b64(Buffer.concat([Buffer.from('Ed'), id, raw]))}\n`);
  return { privateKey, id, pubkey };
}

/** A minisign signature file of `bytes` (prehashed "ED" by default, legacy "Ed" signs the file itself). */
function signWith(key, bytes, { prehashed = true, comment = 'timestamp:1\tfile:x\tversion:0.1.3', id = key.id } = {}) {
  const message = prehashed ? createHash('blake2b512').update(bytes).digest() : bytes;
  const sig = sign(null, message, key.privateKey);
  const global = sign(null, Buffer.concat([sig, Buffer.from(comment)]), key.privateKey);
  const body = Buffer.concat([Buffer.from(prehashed ? 'ED' : 'Ed'), id, sig]);
  return b64(`untrusted comment: signature\n${b64(body)}\ntrusted comment: ${comment}\n${b64(global)}\n`);
}

const file = Buffer.from('the bytes of an update file, long enough to be a file'.repeat(40));

test('a good file passes, in the prehashed and in the legacy form', () => {
  const key = makeKey();
  assert.equal(problemsWithSignedBytes(file, signWith(key, file), key.pubkey), null);
  assert.equal(problemsWithSignedBytes(file, signWith(key, file, { prehashed: false }), key.pubkey), null);
});

test("minisign's own published test vector verifies (the Node steps equal the real ones)", () => {
  // The public test data of the minisign project (also used by the app's tests): a key and a signature of "test".
  const pubkey = b64('untrusted comment: minisign public key E7620F1842B4E81F\nRWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3');
  const signature = b64('untrusted comment: signature from minisign secret key\nRUQf6LRCGA9i559r3g7V1qNyJDApGip8MfqcadIgT9CuhV3EMhHoN1mGTkUidF/z7SrlQgXdy8ofjb7bNJJylDOocrCo8KLzZwo=\ntrusted comment: timestamp:1556193335\tfile:test\ny/rUw2y8/hOUYjZU71eHp/Wo1KZ40fGy2VJEDl34XMJM+TX48Ss/17u3IvIfbVR1FkZZSNCisQbuQY+bHwhEBg==');
  assert.equal(problemsWithSignedBytes(Buffer.from('test'), signature, pubkey), null);
  assert.match(problemsWithSignedBytes(Buffer.from('Test'), signature, pubkey), /does not match the file/);
});

test('one changed byte fails', () => {
  const key = makeKey();
  const sig = signWith(key, file);
  const changed = Buffer.from(file);
  changed[changed.length >> 1] ^= 1;
  assert.match(problemsWithSignedBytes(changed, sig, key.pubkey), /does not match the file/);
  assert.match(problemsWithSignedBytes(file.subarray(0, file.length - 1), sig, key.pubkey), /does not match the file/);
});

test('a signature from another key fails', () => {
  const ours = makeKey();
  const theirs = makeKey();
  assert.match(problemsWithSignedBytes(file, signWith(theirs, file), ours.pubkey), /different key/);
  // The same key id on another key pair: the id matches, the signature does not.
  const lookalike = makeKey();
  const forged = signWith({ ...lookalike, id: ours.id }, file, { id: ours.id });
  assert.match(problemsWithSignedBytes(file, forged, ours.pubkey), /does not match the file/);
});

test('a signature over other bytes fails', () => {
  const key = makeKey();
  const other = Buffer.from('some other file');
  assert.match(problemsWithSignedBytes(file, signWith(key, other), key.pubkey), /does not match the file/);
});

test('a changed trusted comment fails (its own signature is checked too)', () => {
  const key = makeKey();
  const sig = Buffer.from(signWith(key, file), 'base64').toString().replace('version:0.1.3', 'version:9.9.9');
  assert.match(problemsWithSignedBytes(file, b64(sig), key.pubkey), /trusted comment does not match/);
});

test('a damaged signature or key is refused with a sentence, not an exception', () => {
  const key = makeKey();
  assert.match(problemsWithSignedBytes(file, '', key.pubkey), /incomplete/);
  assert.match(problemsWithSignedBytes(file, b64('untrusted comment: x\nshort\ntrusted comment: y\nz\n'), key.pubkey), /wrong shape|not readable/);
  assert.match(problemsWithSignedBytes(file, signWith(key, file), b64('untrusted comment: k\nnope\n')), /not a minisign key/);
});

/** A folder with the Windows job's files and a manifest that names them, for the address and name tests. */
function windowsSet({ name = 'FlowShip_0.1.3_x64-setup.exe', key = makeKey(), repoName = 'nealrau/flowship' } = {}) {
  const dir = mkdtempSync(join(tmpdir(), 'flowship-verify-'));
  writeFileSync(join(dir, name), file);
  const signature = signWith(key, file);
  writeFileSync(join(dir, `${name}.sig`), `${signature}\n`);
  const url = `https://github.com/${repoName}/releases/download/v0.1.3/${name}`;
  const entry = { url, signature };
  return { dir, key, entry, manifest: { platforms: { 'windows-x86_64-nsis': entry, 'windows-x86_64': entry } }, opts: { repo: 'nealrau/flowship', product: 'FlowShip', pubkey: key.pubkey } };
}

test('the Windows installer: right name, exact address, the signature holds over its bytes', () => {
  const s = windowsSet();
  try {
    assert.deepEqual(problemsWithWindows(s.manifest, s.dir, '0.1.3', s.opts), []);
    // The installer's bytes changed after signing.
    writeFileSync(join(s.dir, 'FlowShip_0.1.3_x64-setup.exe'), 'something else');
    assert.ok(problemsWithWindows(s.manifest, s.dir, '0.1.3', s.opts).some((p) => /does not match the file/.test(p)));
  } finally {
    rmSync(s.dir, { recursive: true, force: true });
  }
});

test('the installer must be called exactly <product>_<version>_x64-setup.exe', () => {
  for (const name of ['FlowShip-Beta_0.1.3_x64-setup.exe', 'FlowShip_0.1.3-rc_x64-setup.exe', 'xFlowShip_0.1.3_x64-setup.exe']) {
    const s = windowsSet({ name });
    try {
      const problems = problemsWithWindows(s.manifest, s.dir, '0.1.3', s.opts);
      assert.ok(problems.some((p) => /is called .*, not FlowShip_0\.1\.3_x64-setup\.exe/.test(p)), `${name}: ${problems}`);
    } finally {
      rmSync(s.dir, { recursive: true, force: true });
    }
  }
});

test('the address must be exactly the repository, the tag and the file, not just end with the file name', () => {
  const s = windowsSet();
  try {
    const name = 'FlowShip_0.1.3_x64-setup.exe';
    const good = expectedUrl('nealrau/flowship', '0.1.3', name);
    assert.equal(good, `https://github.com/nealrau/flowship/releases/download/v0.1.3/${name}`);
    for (const url of [`https://evil.example/${name}`, `https://github.com/other/repo/releases/download/v0.1.3/${name}`, `https://github.com/nealrau/flowship/releases/download/v0.1.2/${name}`, `https://github.com/nealrau/flowship/releases/download/v0.1.3/sub/${name}`, `http://github.com/nealrau/flowship/releases/download/v0.1.3/${name}`]) {
      const manifest = { platforms: { 'windows-x86_64-nsis': { ...s.entry, url }, 'windows-x86_64': s.entry } };
      assert.ok(problemsWithWindows(manifest, s.dir, '0.1.3', s.opts).some((p) => p.startsWith('windows-x86_64-nsis names')), url);
    }
  } finally {
    rmSync(s.dir, { recursive: true, force: true });
  }
});

/** A Mac archive and a manifest naming it under both Mac keys. */
function macSet() {
  const key = makeKey();
  const dir = mkdtempSync(join(tmpdir(), 'flowship-verify-'));
  const archive = join(dir, 'FlowShip_aarch64.app.tar.gz');
  writeFileSync(archive, file);
  const entry = { url: expectedUrl('nealrau/flowship', '0.1.3', 'FlowShip_aarch64.app.tar.gz'), signature: signWith(key, file) };
  const platforms = { 'darwin-aarch64-app': entry, 'darwin-aarch64': entry };
  return { key, dir, archive, entry, platforms, opts: { repo: 'nealrau/flowship', pubkey: key.pubkey } };
}

test('the Mac archive: both entries the app reads, exact address, a signature over its bytes', () => {
  const m = macSet();
  try {
    assert.deepEqual(problemsWithArchive({ platforms: m.platforms }, m.archive, '0.1.3', m.opts), []);
    writeFileSync(m.archive, 'changed');
    const problems = problemsWithArchive({ platforms: m.platforms }, m.archive, '0.1.3', m.opts);
    assert.ok(problems.some((p) => p.startsWith('darwin-aarch64-app:') && /does not match the file/.test(p)) && problems.some((p) => p.startsWith('darwin-aarch64:')), 'both entries are checked');
  } finally {
    rmSync(m.dir, { recursive: true, force: true });
  }
});

test('a wrong darwin-aarch64-app entry fails, whatever darwin-aarch64 says', () => {
  const m = macSet();
  try {
    const other = makeKey();
    const wrong = [
      { ...m.entry, url: 'https://github.com/nealrau/flowship/releases/download/v0.1.2/FlowShip_aarch64.app.tar.gz' },
      { ...m.entry, url: m.entry.url.replace('flowship', 'elsewhere') },
      { ...m.entry, signature: signWith(m.key, Buffer.from('some other file')) },
      { ...m.entry, signature: signWith(other, file) },
    ];
    for (const entry of wrong) {
      const problems = problemsWithArchive({ platforms: { ...m.platforms, 'darwin-aarch64-app': entry } }, m.archive, '0.1.3', m.opts);
      assert.ok(problems.some((p) => p.startsWith('darwin-aarch64-app')), JSON.stringify(entry));
      assert.ok(!problems.some((p) => p.startsWith('darwin-aarch64 ') || p.startsWith('darwin-aarch64:')), 'the good plain entry is not blamed');
    }
  } finally {
    rmSync(m.dir, { recursive: true, force: true });
  }
});

test('a missing darwin-aarch64-app entry fails, because the app reads it first', () => {
  const m = macSet();
  try {
    const { 'darwin-aarch64-app': _gone, ...rest } = m.platforms;
    assert.deepEqual(problemsWithArchive({ platforms: rest }, m.archive, '0.1.3', m.opts), ['the manifest has no darwin-aarch64-app entry']);
    assert.deepEqual(problemsWithArchive({ platforms: {} }, m.archive, '0.1.3', m.opts), ['the manifest has no darwin-aarch64-app entry', 'the manifest has no darwin-aarch64 entry']);
  } finally {
    rmSync(m.dir, { recursive: true, force: true });
  }
});

test('the entries the app reads are the ones its source names, and the manifest may have no others', () => {
  const reads = appReads();
  assert.deepEqual(reads, { darwin: ['darwin-aarch64-app', 'darwin-aarch64'], windows: ['windows-x86_64-nsis', 'windows-x86_64'] });
  const all = ['darwin-aarch64', 'darwin-aarch64-app', 'windows-x86_64', 'windows-x86_64-nsis'];
  const entry = { url: 'u', signature: 's' };
  const manifestOf = (keys) => ({ platforms: Object.fromEntries(keys.map((k) => [k, entry])) });
  assert.deepEqual(problemsWithEntries(manifestOf(all), all), []);
  // A Mac-only release (no Windows build) is fine, but both Mac entries are required.
  assert.deepEqual(problemsWithEntries(manifestOf(['darwin-aarch64', 'darwin-aarch64-app']), ['darwin-aarch64', 'darwin-aarch64-app']), []);
  assert.ok(problemsWithEntries(manifestOf(['darwin-aarch64']), ['darwin-aarch64']).some((p) => /reads darwin-aarch64-app on darwin/.test(p)), 'the platform list must include what the app reads');
  assert.ok(problemsWithEntries(manifestOf(all), ['darwin-aarch64', 'darwin-aarch64-app', 'windows-x86_64']).some((p) => /reads windows-x86_64-nsis on windows/.test(p)), 'a Windows build needs both Windows entries');
  // An unknown or stale entry in the manifest, or an unknown platform in the list.
  for (const extra of ['darwin-x86_64', 'linux-x86_64', 'windows-aarch64', 'darwin-aarch64-dmg']) {
    assert.ok(problemsWithEntries(manifestOf([...all, extra]), all).some((p) => p.includes(`an entry for ${extra}`)), extra);
  }
  assert.ok(problemsWithEntries(manifestOf(all), [...all, 'linux-x86_64']).some((p) => /linux-x86_64 is not a platform the app reads/.test(p)));
  // An entry the manifest has but the release does not build.
  assert.ok(problemsWithEntries(manifestOf(all), ['darwin-aarch64', 'darwin-aarch64-app']).some((p) => /windows-x86_64-nsis, which this release does not build/.test(p)));
});

test('strict base64: a stray character, a space, a wrong length or a non-canonical tail is refused', () => {
  const good = b64('hello world, this is fine');
  assert.equal(strictBase64(good).toString(), 'hello world, this is fine');
  for (const bad of [`${good.slice(0, 4)}!${good.slice(4)}`, `${good.slice(0, 4)} ${good.slice(4)}`, `${good}\n`, good.slice(0, -1), `${good}=`, 'QQ=', 'QR==']) {
    assert.throws(() => strictBase64(bad), /base64/, JSON.stringify(bad));
  }
});

test('a signature with a stray character or a space inside fails the check, outside and inside', () => {
  const key = makeKey();
  const sig = signWith(key, file);
  const at = sig.length >> 1;
  for (const bad of [`${sig.slice(0, at)}!${sig.slice(at)}`, `${sig.slice(0, at)} ${sig.slice(at)}`, `${sig.slice(0, at)}\n${sig.slice(at)}`]) {
    assert.match(problemsWithSignedBytes(file, bad, key.pubkey), /not readable.*base64/, JSON.stringify(bad.slice(at - 3, at + 3)));
  }
  // The same inside the signature file: a space in the inner signature line.
  const text = Buffer.from(sig, 'base64').toString();
  const inner = text.split('\n');
  inner[1] = `${inner[1].slice(0, 10)} ${inner[1].slice(10)}`;
  assert.match(problemsWithSignedBytes(file, b64(inner.join('\n')), key.pubkey), /not readable.*base64/);
  // And in the key.
  assert.match(problemsWithSignedBytes(file, sig, `${key.pubkey.slice(0, 20)}!${key.pubkey.slice(20)}`), /not readable.*base64/);
});

test('a flag with no value, or another flag after it, is an error and never skipped', () => {
  for (const args of [['latest.json', '0.1.3', '--key', 'stable', 'darwin-aarch64', '--windows'], ['latest.json', '0.1.3', '--key', 'stable', '--windows', '--bundle', 'x', 'darwin-aarch64'], ['latest.json', '0.1.3', 'darwin-aarch64', '--key']]) {
    const run = spawnSync('node', [script, ...args], { encoding: 'utf8' });
    assert.equal(run.status, 2, `${args.join(' ')}: ${run.stderr}`);
    assert.match(run.stderr, /needs a value/);
  }
  // Unknown flags are refused too.
  const run = spawnSync('node', [script, 'latest.json', '0.1.3', '--key', 'stable', '--windowz', 'a', 'darwin-aarch64'], { encoding: 'utf8' });
  assert.equal(run.status, 2);
  assert.match(run.stderr, /unknown or misplaced option/);
});
