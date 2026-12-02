#!/usr/bin/env node
// Packs Flow's MCP server as an MCP Bundle (.mcpb) for the official MCP Registry, and writes the
// registry entry (server.json) that points at it. The release workflow runs this, uploads the
// bundle to the GitHub release, and publishes server.json once the release is public (D72,
// docs/submit-plugin.md).
//
//   node scripts/build-mcpb.mjs <output folder>
//
// The bundle's server is the plugin's launcher script, which starts the signed flowship-mcp inside
// the installed FlowShip.app. So the bundle holds no binary of its own, and it needs the app,
// which keeps the macOS permissions; the manifest and the registry description say so.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { chmodSync, copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const repo = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const [outArg] = process.argv.slice(2);
if (!outArg) {
  console.error('usage: node scripts/build-mcpb.mjs <output folder>');
  process.exit(2);
}

const brand = JSON.parse(readFileSync(join(repo, 'brand.json'), 'utf8'));
const { version } = JSON.parse(readFileSync(join(repo, 'apps/desktop/package.json'), 'utf8'));
const [owner] = brand.repo.split('/');
const slug = brand.name.toLowerCase();
const server = brand.assistantName.toLowerCase();
const repoUrl = `https://github.com/${brand.repo}`;
const docs = (path) => `${repoUrl}/blob/${brand.channels.stable.branch}/${path}`;
const assetName = `flowship-mcp-${version}-darwin-arm64.mcpb`;
const description = `Native macOS computer use through the ${brand.name} app: accessibility tree, press, type, menus, OCR.`;
if (description.length > 100) throw new Error(`registry description is ${description.length} chars, max 100`);

const out = resolve(outArg);
const stage = join(out, 'bundle');
rmSync(stage, { recursive: true, force: true });
mkdirSync(join(stage, 'server'), { recursive: true });
const launcher = join(repo, 'plugins', brand.name.toLowerCase(), 'bin', 'flowship-mcp');
if (!existsSync(launcher)) throw new Error(`missing ${launcher}`);
copyFileSync(launcher, join(stage, 'server', 'flowship-mcp'));
chmodSync(join(stage, 'server', 'flowship-mcp'), 0o755);
copyFileSync(join(repo, 'plugins', slug, 'icon.png'), join(stage, 'icon.png'));

const manifest = {
  manifest_version: '0.3',
  name: slug,
  display_name: brand.name,
  version,
  description: `${description.replace(/\.$/, '')}. Requires the ${brand.name} app (Apple Silicon), which keeps permissions, approvals, and the activity log.`,
  author: { name: owner, url: `https://github.com/${owner}` },
  repository: { type: 'git', url: repoUrl },
  homepage: repoUrl,
  documentation: docs('docs/mcp.md'),
  support: `${repoUrl}/issues`,
  icon: 'icon.png',
  server: {
    type: 'binary',
    entry_point: 'server/flowship-mcp',
    mcp_config: { command: '${__dirname}/server/flowship-mcp', args: [] },
  },
  tools_generated: true,
  keywords: ['macos', 'computer-use', 'accessibility', 'local'],
  license: 'MIT OR Apache-2.0',
  privacy_policies: [docs('docs/privacy.md')],
  compatibility: { platforms: ['darwin'] },
};
writeFileSync(join(stage, 'manifest.json'), `${JSON.stringify(manifest, null, 2)}\n`);

const bundlePath = join(out, assetName);
rmSync(bundlePath, { force: true });
// -X leaves out extra file attributes so the archive only carries what the bundle needs.
execFileSync('zip', ['-X', '-q', '-r', bundlePath, 'manifest.json', 'icon.png', 'server'], { cwd: stage });
const sha256 = createHash('sha256').update(readFileSync(bundlePath)).digest('hex');

const serverJson = {
  $schema: 'https://static.modelcontextprotocol.io/schemas/2025-12-11/server.schema.json',
  name: `io.github.${owner}/${slug}`,
  title: brand.name,
  description,
  version,
  websiteUrl: repoUrl,
  repository: { url: repoUrl, source: 'github' },
  packages: [
    {
      registryType: 'mcpb',
      identifier: `${repoUrl}/releases/download/v${version}/${assetName}`,
      fileSha256: sha256,
      transport: { type: 'stdio' },
    },
  ],
  _meta: { 'io.modelcontextprotocol.registry/publisher-provided': { serverName: server, requires: `${brand.name} for macOS` } },
};
writeFileSync(join(out, 'server.json'), `${JSON.stringify(serverJson, null, 2)}\n`);
rmSync(stage, { recursive: true, force: true });
console.log(`${bundlePath}\nsha256 ${sha256}\n${join(out, 'server.json')}`);
