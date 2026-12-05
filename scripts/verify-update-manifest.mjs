#!/usr/bin/env node
// Looks at a release's latest.json before anyone can be offered it, with the same rules the app applies
// (crates/flowship-core/src/update.rs): the version is the one being released, every platform that was
// built has an entry, each signature is a whole minisign signature made by the right update key for this
// kind of build, the signature names the exact version it was made for, and every address is https.
// With --bundle it also opens the Mac update archive and checks that the app inside says the same version.
// With --windows it checks the Windows job's files in a folder: exactly one <product>_<version>_x64-setup.exe with
// its .sig next to it, and that the manifest's windows-x86_64-nsis entry (and the plain windows-x86_64 one) name that
// installer and carry that .sig.
//
// Every address must be exactly https://github.com/<owner>/<repo>/releases/download/v<version>/<file>, and every
// signature is checked against the bytes of the file it belongs to, with the steps the app takes (minisign,
// Ed25519; the prehashed form "ED" signs the BLAKE2b-512 of the file): the key id matches, the signature holds over
// the file, and the trusted comment's own signature holds. So the Mac archive (--bundle) and the Windows installer
// (--windows) must be given for the platforms that name them.
//
//   node scripts/verify-update-manifest.mjs <latest.json> <version> --key stable|dev [--repo owner/name] [--bundle <app.tar.gz>] [--windows <folder>] <platform key> [...]
//
//   --key stable   a release: signed by the Stable key (plugins.updater.pubkey in tauri.conf.json)
//   --key dev      a dev build: signed by the Dev key (channels.dev.pubkey in brand.json)
//   --repo         the repository the addresses must name (default: GITHUB_REPOSITORY, else brand.json)
//
// The release workflows run this before a dev build becomes the dev channel and before a stable draft
// is declared finished. Exit 0 when the manifest is fine, 1 with the reasons when it is not, 2 for a command
// line that is wrong (a flag with no value is an error, never skipped).
import { execFileSync } from 'node:child_process';
import { createHash, createPublicKey, verify as cryptoVerify } from 'node:crypto';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const repo = resolve(dirname(fileURLToPath(import.meta.url)), '..');

/**
 * Strict base64, as the app's verifier reads it: only the base64 alphabet and padding, a length that is a multiple of
 * four, and bytes that encode back to exactly the same text. Node's own decoder drops stray characters and spaces, so a
 * signature with junk in it would pass here and then fail in every app; this refuses it. Throws.
 */
export function strictBase64(text, what = 'a base64 value') {
  const s = String(text);
  if (!/^[A-Za-z0-9+/]*={0,2}$/.test(s) || s.length % 4 !== 0) throw new Error(`${what} is not strict base64 (a stray character, a space or a wrong length)`);
  const bytes = Buffer.from(s, 'base64');
  if (bytes.toString('base64') !== s) throw new Error(`${what} is not canonical base64`);
  return bytes;
}
const b64 = (text) => strictBase64(text);
const lines = (base64File) => b64(base64File).toString('utf8').split('\n').map((l) => l.replace(/\r$/, ''));
/** Runs a check that may throw on bad base64 and turns that into a sentence. */
const sentence = (check) => {
  try {
    return check();
  } catch (e) {
    return `the signature or key is not readable: ${e.message}`;
  }
};

export function keyIdOfPublicKey(pubkey) {
  const body = b64(lines(pubkey)[1] ?? '');
  if (body.length !== 42 || body.subarray(0, 2).toString() !== 'Ed') throw new Error('the public key is not a minisign key');
  return body.subarray(2, 10).toString('hex');
}

/** The trusted comment of a signature file (base64 of the `.sig` text), unchecked. */
export function trustedCommentOf(signature) {
  const line = lines(signature)[2] ?? '';
  return line.startsWith('trusted comment: ') ? line.slice('trusted comment: '.length) : '';
}

export function signedVersionOf(signature) {
  return trustedCommentOf(signature)
    .split('\t')
    .map((f) => f.match(/^version:(.*)$/)?.[1])
    .find(Boolean);
}

const norm = (v) => String(v).replace(/^v/, '');

export function problemsWithSignature(signature, keyId, version) {
  return sentence(() => problemsWithSignatureStrict(signature, keyId, version));
}

function problemsWithSignatureStrict(signature, keyId, version) {
  const l = lines(signature);
  if (l.length < 4 || !l[0].startsWith('untrusted comment:') || !l[2].startsWith('trusted comment:')) return 'the signature file is incomplete';
  const body = b64(l[1]);
  const alg = body.subarray(0, 2).toString();
  if (body.length !== 74 || (alg !== 'Ed' && alg !== 'ED')) return 'the signature has the wrong shape';
  if (b64(l[3]).length !== 64) return 'the signature file is incomplete';
  if (body.subarray(2, 10).toString('hex') !== keyId) return 'the signature was made by a different key than the one this kind of build must be signed with';
  const signed = signedVersionOf(signature);
  if (!signed) return 'the signature does not name the version it was made for (the Tauri build writes version: into it; hand signing needs --app-version)';
  if (norm(signed) !== norm(version)) return `the signature was made for ${signed}, not ${version}`;
  return null;
}

const SPKI_ED25519 = Buffer.from('302a300506032b6570032100', 'hex');

/**
 * Does `bytes` match `signature` (base64 of a minisign .sig file) under `pubkey` (base64 of the .pub file)? The same
 * steps the app takes: the key id matches, the signature holds over the file (or over its BLAKE2b-512 for the
 * prehashed algorithm "ED"), and the trusted comment's own signature holds. Returns a sentence, or null when it holds.
 */
export function problemsWithSignedBytes(bytes, signature, pubkey) {
  return sentence(() => problemsWithSignedBytesStrict(bytes, signature, pubkey));
}

function problemsWithSignedBytesStrict(bytes, signature, pubkey) {
  const l = lines(signature);
  if (l.length < 4 || !l[0].startsWith('untrusted comment:') || !l[2].startsWith('trusted comment: ')) return 'the signature file is incomplete';
  const body = b64(l[1]);
  const alg = body.subarray(0, 2).toString();
  const global = b64(l[3]);
  if (body.length !== 74 || (alg !== 'Ed' && alg !== 'ED') || global.length !== 64) return 'the signature has the wrong shape';
  const keyBody = b64(lines(pubkey)[1] ?? '');
  if (keyBody.length !== 42 || keyBody.subarray(0, 2).toString() !== 'Ed') return 'the public key is not a minisign key';
  if (!body.subarray(2, 10).equals(keyBody.subarray(2, 10))) return 'the signature was made by a different key';
  const key = createPublicKey({ key: Buffer.concat([SPKI_ED25519, keyBody.subarray(10)]), format: 'der', type: 'spki' });
  const sig = body.subarray(10);
  const message = alg === 'ED' ? createHash('blake2b512').update(bytes).digest() : bytes;
  if (!cryptoVerify(null, message, key, sig)) return 'the signature does not match the file';
  const comment = Buffer.from(l[2].slice('trusted comment: '.length), 'utf8');
  if (!cryptoVerify(null, Buffer.concat([sig, comment]), key, global)) return 'the trusted comment does not match its signature';
  return null;
}

/**
 * The manifest entries the app reads, system by system: its `target_keys` tries `<os>-<arch>-<installer>` and then
 * `<os>-<arch>`, with the installer kind `fn installer()` names for each system. Read from the source, so a change of
 * either is noticed here. The release builds the Mac on Apple silicon and Windows on x86_64.
 */
export function appReads() {
  const updater = readFileSync(join(repo, 'apps/desktop/src-tauri/src/updater.rs'), 'utf8');
  const core = readFileSync(join(repo, 'crates/flowship-core/src/update.rs'), 'utf8');
  if (!/keys\.push\(format!\("\{os\}-\{arch\}-\{i\}"\)\);\s*\}\s*keys\.push\(format!\("\{os\}-\{arch\}"\)\);/.test(core)) throw new Error('flowship_core::update::target_keys no longer tries <os>-<arch>-<installer> then <os>-<arch>; update scripts/verify-update-manifest.mjs');
  const kind = (os) => new RegExp(`cfg!\\(target_os = "${os}"\\) \\{\\s*Some\\("(\\w+)"\\)`).exec(updater.slice(updater.indexOf('fn installer()')))?.[1];
  const mac = kind('macos');
  const win = kind('windows');
  if (!mac || !win) throw new Error('updater.rs fn installer() no longer names the bundle kind for macOS and Windows; update scripts/verify-update-manifest.mjs');
  return { darwin: [`darwin-aarch64-${mac}`, 'darwin-aarch64'], windows: [`windows-x86_64-${win}`, 'windows-x86_64'] };
}

/**
 * The manifest's entries against the platforms this release builds: every platform must be one the app reads, the
 * app's entries for each system that is built must all be present (the Mac always), and the manifest may have no
 * entry beyond them (a stale or unknown entry would be published and could never be changed).
 */
export function problemsWithEntries(manifest, platforms, reads = appReads()) {
  const problems = [];
  const all = [...reads.darwin, ...reads.windows];
  for (const p of platforms) if (!all.includes(p)) problems.push(`${p} is not a platform the app reads (it reads ${all.join(', ')})`);
  for (const [system, keys] of Object.entries(reads)) {
    const built = platforms.filter((p) => keys.includes(p));
    if (system === 'windows' && built.length === 0) continue;
    for (const key of keys) if (!platforms.includes(key)) problems.push(`the app reads ${key} on ${system}, but this release does not list it`);
  }
  for (const key of Object.keys(manifest.platforms ?? {})) {
    if (!platforms.includes(key)) problems.push(`the manifest has an entry for ${key}, which this release does not build`);
  }
  return problems;
}

/** The address a release asset must have, exactly. */
export function expectedUrl(repoName, version, file) {
  return `https://github.com/${repoName}/releases/download/v${norm(version)}/${file}`;
}

export function problemsWithManifest(manifest, version, platforms, pubkey) {
  const problems = [];
  const keyId = keyIdOfPublicKey(pubkey);
  if (manifest.version !== version) problems.push(`version is ${manifest.version}, expected ${version}`);
  for (const key of platforms) {
    const entry = manifest.platforms?.[key];
    if (!entry) {
      problems.push(`no entry for ${key}`);
      continue;
    }
    if (!/^https:\/\//.test(entry.url ?? '')) problems.push(`${key}: the address is not https`);
    if (!entry.signature) problems.push(`${key}: no signature`);
    else {
      const why = problemsWithSignature(entry.signature, keyId, version);
      if (why) problems.push(`${key}: ${why}`);
    }
  }
  return problems;
}

/** The app inside a `.app.tar.gz` must say the version being released, in full, and be this app. */
export function problemsWithBundle(archive, version, bundleId) {
  const names = execFileSync('tar', ['-tzf', archive], { encoding: 'utf8' }).split('\n');
  const plist = names.find((n) => /^[^/]+\.app\/Contents\/Info\.plist$/.test(n));
  if (!plist) return ['the archive holds no app with an Info.plist'];
  const text = execFileSync('tar', ['-xzOf', archive, plist], { encoding: 'utf8' });
  const read = (key) => text.match(new RegExp(`<key>${key}</key>\\s*<string>([^<]*)</string>`))?.[1];
  const problems = [];
  if (read('CFBundleIdentifier') !== bundleId) problems.push(`the app inside is ${read('CFBundleIdentifier')}, not ${bundleId}`);
  if (norm(read('CFBundleShortVersionString') ?? '') !== norm(version)) problems.push(`the app inside says version ${read('CFBundleShortVersionString')}, not ${version}`);
  return problems;
}

/**
 * The Mac archive and every Mac entry the manifest has for it (`darwin-aarch64-app`, which the app reads first, and
 * `darwin-aarch64`): each must be present, at the archive's exact address, with a signature that holds over its bytes.
 * `opts`: { repo, pubkey, keys } (no pubkey: the signature is not checked against the bytes).
 */
export function problemsWithArchive(manifest, archive, version, opts) {
  const problems = [];
  const file = basename(archive);
  const want = expectedUrl(opts.repo, version, file);
  for (const key of opts.keys ?? ['darwin-aarch64-app', 'darwin-aarch64']) {
    const entry = manifest.platforms?.[key];
    if (!entry) {
      problems.push(`the manifest has no ${key} entry`);
      continue;
    }
    if (entry.url !== want) problems.push(`${key} names ${entry.url}, not ${want}`);
    if (opts.pubkey) {
      const why = problemsWithSignedBytes(readFileSync(archive), entry.signature ?? '', opts.pubkey);
      if (why) problems.push(`${key}: ${why} (${file})`);
    }
  }
  return problems;
}

/**
 * The Windows installer the job built, and what the manifest says about it. `dir` holds the release's files.
 * `opts`: { repo, product, pubkey }. The installer's name is exactly <product>_<version>_x64-setup.exe, both entries
 * name it at its exact address, carry the text of its .sig, and (with a pubkey) the signature holds over its bytes.
 */
export function problemsWithWindows(manifest, dir, version, opts = {}) {
  const problems = [];
  const names = readdirSync(dir);
  const installers = names.filter((n) => /_x64-setup\.exe$/.test(n));
  if (installers.length !== 1) {
    return [`expected exactly one *_x64-setup.exe from the Windows job, found ${installers.length}`];
  }
  const exe = installers[0];
  const product = opts.product ?? exe.split('_')[0];
  const wanted = `${product}_${norm(version)}_x64-setup.exe`;
  if (exe !== wanted) problems.push(`the installer is called ${exe}, not ${wanted}`);
  const sigPath = join(dir, `${exe}.sig`);
  if (!existsSync(sigPath)) problems.push(`${exe} has no .sig file next to it`);
  const sig = existsSync(sigPath) ? readFileSync(sigPath, 'utf8').trim() : null;
  for (const key of ['windows-x86_64-nsis', 'windows-x86_64']) {
    const entry = manifest.platforms?.[key];
    if (!entry) {
      problems.push(`the manifest has no ${key} entry`);
      continue;
    }
    if (opts.repo) {
      const want = expectedUrl(opts.repo, version, exe);
      if (entry.url !== want) problems.push(`${key} names ${entry.url}, not ${want}`);
    } else {
      const named = decodeURIComponent(String(entry.url ?? '').split('/').pop() ?? '');
      if (named !== exe) problems.push(`${key} names ${named || 'nothing'}, not the installer the job built (${exe})`);
    }
    if (sig !== null && String(entry.signature ?? '').trim() !== sig) problems.push(`${key} carries a signature that is not the one in ${exe}.sig`);
    if (opts.pubkey) {
      const why = problemsWithSignedBytes(readFileSync(join(dir, exe)), entry.signature ?? '', opts.pubkey);
      if (why) problems.push(`${key}: ${why} (${exe})`);
    }
  }
  return problems;
}

export function publicKeyFor(kind) {
  if (kind === 'stable') return JSON.parse(readFileSync(join(repo, 'apps/desktop/src-tauri/tauri.conf.json'), 'utf8')).plugins.updater.pubkey;
  const dev = JSON.parse(readFileSync(join(repo, 'brand.json'), 'utf8')).channels?.dev?.pubkey;
  if (!dev) throw new Error('brand.json has no channels.dev.pubkey: make the Dev key first (docs/flow-upgrade/owner-steps-updates.md)');
  return dev;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2);
  const usage = 'usage: node scripts/verify-update-manifest.mjs <latest.json> <version> --key stable|dev [--repo owner/name] [--bundle <app.tar.gz>] [--windows <folder>] <platform key> [...]';
  const fail2 = (why) => {
    console.error(`update manifest: ${why}\n${usage}`);
    process.exit(2);
  };
  /** A flag takes the next argument. A flag with nothing after it, or another flag, is an error, never skipped. */
  for (const flag of ['--key', '--repo', '--bundle', '--windows']) {
    args.forEach((a, i) => {
      if (a === flag && (args[i + 1] === undefined || args[i + 1] === '' || args[i + 1].startsWith('--'))) fail2(`${flag} needs a value`);
    });
  }
  const take = (flag) => {
    const i = args.indexOf(flag);
    return i < 0 ? undefined : args.splice(i, 2)[1];
  };
  const kind = take('--key');
  const bundle = take('--bundle');
  const windows = take('--windows');
  const repoName = take('--repo') ?? process.env.GITHUB_REPOSITORY ?? JSON.parse(readFileSync(join(repo, 'brand.json'), 'utf8')).repo;
  const stray = args.filter((a) => a.startsWith('--'));
  if (stray.length) fail2(`unknown or misplaced option ${stray[0]}`);
  const [file, version, ...platforms] = args;
  if (!file || !version || platforms.length === 0 || !['stable', 'dev'].includes(kind ?? '')) fail2('missing arguments');
  try {
    const manifest = JSON.parse(readFileSync(file, 'utf8'));
    const pubkey = publicKeyFor(kind);
    const brand = JSON.parse(readFileSync(join(repo, 'brand.json'), 'utf8'));
    const conf = JSON.parse(readFileSync(join(repo, 'apps/desktop/src-tauri/tauri.conf.json'), 'utf8'));
    const problems = [...problemsWithEntries(manifest, platforms), ...problemsWithManifest(manifest, version, platforms, pubkey)];
    // A platform that names a file needs that file given, so its signature is checked against its bytes.
    if (platforms.some((p) => p.startsWith('darwin-')) && !bundle) problems.push('a Mac platform is required but --bundle <app.tar.gz> was not given, so its signature cannot be checked against the file');
    if (platforms.some((p) => p.startsWith('windows-')) && !windows) problems.push('a Windows platform is required but --windows <folder> was not given, so its signature cannot be checked against the installer');
    if (windows) problems.push(...problemsWithWindows(manifest, windows, version, { repo: repoName, product: conf.productName, pubkey }));
    if (bundle) {
      problems.push(...problemsWithBundle(bundle, version, brand.bundleId));
      problems.push(...problemsWithArchive(manifest, bundle, version, { repo: repoName, pubkey }));
    }
    if (problems.length) {
      for (const p of problems) console.error(`update manifest: ${p}`);
      process.exit(1);
    }
    console.log(`update manifest ok: ${version} for ${platforms.join(', ')}, signed with the ${kind} key, signatures checked against the files`);
  } catch (e) {
    console.error(`update manifest: ${e.message}`);
    process.exit(1);
  }
}
