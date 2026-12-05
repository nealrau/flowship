#!/usr/bin/env node
// Checks the Chrome extension against what the Chrome Web Store needs, and that it packs to a zip:
// manifest version 3, the fewest permissions (each with a written reason), no remote code and no
// network calls, icons of the right sizes, a version that matches the app, the fixed development id
// derived from the manifest key, and the native messaging host name FlowShip registers.
//
//   node scripts/check-extension.mjs
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, dirname, extname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { ICON_SIZES, appVersion, buildZip, extensionDir, listFiles } from './build-extension.mjs';

const repo = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const problems = [];
const expect = (ok, message) => {
  if (!ok) problems.push(message);
};
const readJson = (path) => JSON.parse(readFileSync(path, 'utf8'));
const inExt = (...p) => join(extensionDir, ...p);

const manifest = readJson(inExt('manifest.json'));
const reasons = readJson(inExt('permissions.json'));
const ids = readJson(inExt('ids.json'));

/* ---- the manifest */
expect(manifest.manifest_version === 3, 'manifest_version must be 3');
expect(typeof manifest.name === 'string' && manifest.name.length > 0 && manifest.name.length <= 75, 'name is required, 75 characters at most');
expect(typeof manifest.description === 'string' && manifest.description.length > 0 && manifest.description.length <= 132, 'description is required, 132 characters at most');
expect(/^\d+(\.\d+){0,3}$/.test(manifest.version ?? ''), 'version must be 1 to 4 dot-separated numbers');
expect(manifest.version === appVersion(), `version ${manifest.version} should match the app version ${appVersion()}, since each store upload needs a higher one`);
expect(!manifest.content_security_policy, 'no content_security_policy: the default one is the strictest Chrome allows');
expect(!manifest.externally_connectable, 'no externally_connectable: no web page may talk to the extension');
expect(!manifest.content_scripts, 'no content_scripts: pages get code only when a task asks, through scripting');
expect(!manifest.web_accessible_resources, 'no web_accessible_resources');
expect(manifest.background?.service_worker && existsSync(inExt(manifest.background.service_worker)), 'background.service_worker must exist');
expect(manifest.action?.default_popup && existsSync(inExt(manifest.action.default_popup)), 'action.default_popup must exist');

/* ---- permissions: the fewest that do the job, each with a reason */
const ALLOWED = ['nativeMessaging', 'scripting', 'alarms'];
const NEVER = ['tabs', 'activeTab', 'debugger', 'cookies', 'history', 'webRequest', 'webRequestBlocking', 'declarativeNetRequest', 'management', 'proxy', 'storage', 'unlimitedStorage', 'downloads', 'clipboardRead', 'clipboardWrite', 'bookmarks', 'topSites', 'identity', 'userScripts'];
const declared = manifest.permissions ?? [];
for (const p of declared) {
  expect(ALLOWED.includes(p), `permission "${p}" is not on the list this extension may use (${ALLOWED.join(', ')}); add it with a reason and a decision if it is needed`);
  expect(!NEVER.includes(p), `permission "${p}" is one the extension must not take`);
  expect((reasons.permissions?.[p] ?? '').length >= 40, `permissions.json needs a reason of at least 40 characters for "${p}"`);
}
for (const p of Object.keys(reasons.permissions ?? {})) expect(declared.includes(p), `permissions.json explains "${p}", which the manifest does not ask for`);
expect(!manifest.host_permissions, 'host_permissions must be empty: all-sites access is optional, asked for in the popup');
for (const origin of manifest.optional_host_permissions ?? []) expect((reasons.optional_host_permissions?.[origin] ?? '').length >= 40, `permissions.json needs a reason for the optional host permission "${origin}"`);
expect(!(manifest.optional_permissions ?? []).length, 'optional_permissions is not used');
for (const key of ['singlePurpose', 'remoteCode', 'dataUsage']) expect((reasons[key] ?? '').length > 30, `permissions.json needs "${key}" for the store's privacy tab`);

/* ---- icons */
const png = (path) => {
  const b = readFileSync(path);
  return b.length > 24 && b.subarray(0, 8).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])) ? { w: b.readUInt32BE(16), h: b.readUInt32BE(20) } : null;
};
for (const size of ICON_SIZES) {
  const rel = manifest.icons?.[String(size)];
  expect(rel && existsSync(inExt(rel)), `icons.${size} must name a file`);
  if (rel && existsSync(inExt(rel))) {
    const dims = png(inExt(rel));
    expect(dims && dims.w === size && dims.h === size, `${rel} must be a ${size}x${size} PNG`);
  }
}

/* ---- the key and the ids */
const keyBytes = Buffer.from(manifest.key ?? '', 'base64');
expect(keyBytes.length > 200, 'the manifest needs the development "key" (the store build leaves it out)');
const derived = [...createHash('sha256').update(keyBytes).digest('hex').slice(0, 32)].map((h) => String.fromCharCode(97 + parseInt(h, 16))).join('');
expect(ids.development === derived, `ids.json development id ${ids.development} should be ${derived}, the id the key gives`);
expect(ids.store === '' || /^[a-p]{32}$/.test(ids.store), 'ids.json store id is empty until the first upload, then 32 letters a to p');

/* ---- no remote code, no network */
const sources = listFiles(extensionDir).filter((f) => !f.startsWith('test/') && !f.startsWith('icons/') && ['.js', '.html', '.css', '.json'].includes(extname(f)) && !['package.json', 'permissions.json', 'ids.json'].includes(f));
const FORBIDDEN = [
  [/\beval\s*\(/, 'eval()'],
  [/\bnew\s+Function\s*\(/, 'new Function()'],
  [/\bimportScripts\s*\(/, 'importScripts()'],
  [/\bimport\s*\(\s*['"`]?https?:/, 'a dynamic import from the web'],
  [/\bfrom\s+['"]https?:/, 'an import from the web'],
  [/<script[^>]+src\s*=\s*["']?(https?:)?\/\//i, 'a script from the web'],
  [/<(link|img|iframe)[^>]+(href|src)\s*=\s*["']https?:/i, 'a resource from the web'],
  [/\bfetch\s*\(/, 'fetch()'],
  [/\bXMLHttpRequest\b/, 'XMLHttpRequest'],
  [/\bWebSocket\b/, 'WebSocket'],
  [/\bEventSource\b/, 'EventSource'],
  [/\bsendBeacon\b/, 'sendBeacon'],
  [/setTimeout\s*\(\s*['"`]/, 'setTimeout with a string'],
  [/javascript:/i, 'a javascript: address'],
  [/[—\u{1F300}-\u{1FAFF}☀-➿]/u, 'an em dash or an emoji'],
];
for (const file of sources) {
  const text = readFileSync(inExt(file), 'utf8');
  for (const [pattern, what] of FORBIDDEN) expect(!pattern.test(text), `${file} has ${what}`);
  if (file.endsWith('.html')) expect(!/<script(?![^>]*\bsrc=)[^>]*>/i.test(text), `${file} has an inline script (the extension CSP forbids it)`);
  if (file.endsWith('.html')) expect(!/\son\w+\s*=/i.test(text), `${file} has an inline event handler`);
}
expect(sources.length >= 6, 'expected the extension sources to be found');

/* ---- the host name FlowShip registers is the one the extension asks for */
const hostFromExtension = /HOST_NAME\s*=\s*'([^']+)'/.exec(readFileSync(inExt('src', 'link.js'), 'utf8'))?.[1];
const hostFromApp = /HOST_NAME:\s*&str\s*=\s*"([^"]+)"/.exec(readFileSync(join(repo, 'apps/desktop/src-tauri/src/mcp/browser.rs'), 'utf8'))?.[1];
expect(hostFromExtension && hostFromExtension === hostFromApp, `the extension asks for host "${hostFromExtension}" but FlowShip registers "${hostFromApp}"`);
expect(/^[a-z0-9_]+(\.[a-z0-9_]+)+$/.test(hostFromExtension ?? ''), 'the host name may hold only lowercase letters, digits, underscores, and dots');

/* ---- it packs to a zip the store takes */
let zipInfo = '';
const out = mkdtempSync(join(tmpdir(), 'flowship-ext-'));
try {
  const zip = buildZip(out);
  const entries = execFileSync('unzip', ['-Z1', zip], { encoding: 'utf8' }).split('\n').filter(Boolean);
  expect(entries.includes('manifest.json'), 'the zip needs manifest.json at its root');
  expect(!entries.some((e) => e.startsWith('test/') || e === 'ids.json' || e === 'permissions.json' || e === 'package.json' || e.startsWith('.')), 'the zip holds only what the extension runs');
  for (const f of [manifest.background.service_worker, manifest.action.default_popup, ...Object.values(manifest.icons)]) expect(entries.includes(f), `the zip is missing ${f}`);
  const packed = JSON.parse(execFileSync('unzip', ['-p', zip, 'manifest.json'], { encoding: 'utf8' }));
  expect(!('key' in packed), 'the zipped manifest must not carry the development key');
  expect(packed.version === manifest.version, 'the zipped manifest version differs');
  expect(statSync(zip).size < 20 * 1024 * 1024, 'the zip is far larger than this extension should be');
  zipInfo = `dist/extension/${basename(zip)} (where scripts/build-extension.mjs puts it): ${entries.length} files, ${statSync(zip).size} bytes`;
} catch (e) {
  problems.push(`packing failed: ${e.message}`);
} finally {
  rmSync(out, { recursive: true, force: true });
}

if (problems.length) {
  console.error(`The Chrome extension is not ready for the Web Store:\n- ${problems.join('\n- ')}`);
  process.exit(1);
}
console.log(`Chrome extension ${manifest.version} is ready for the Web Store: manifest v3, ${declared.length} permissions (${declared.join(', ')}), optional ${(manifest.optional_host_permissions ?? []).join(', ')}, no remote code, ${readdirSync(inExt('icons')).length} icons, development id ${derived}. Zip: ${zipInfo}.`);
