#!/usr/bin/env node
// Keeps the plugin and marketplace files in step with brand.json and the app version, so a
// release never ships a plugin that names the wrong app, server, or version (D72).
import { readFileSync, statSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const repo = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const read = (p) => JSON.parse(readFileSync(join(repo, p), 'utf8'));
const brand = read('brand.json');
const { version } = read('apps/desktop/package.json');
const slug = brand.name.toLowerCase();
const server = brand.assistantName.toLowerCase();
const dir = `plugins/${slug}`;
const problems = [];
const expect = (ok, message) => {
  if (!ok) problems.push(message);
};

const claude = read(`${dir}/.claude-plugin/plugin.json`);
const portable = read(`${dir}/plugin.json`);
for (const [file, m] of [[`${dir}/.claude-plugin/plugin.json`, claude], [`${dir}/plugin.json`, portable]]) {
  expect(m.name === slug, `${file}: name should be "${slug}"`);
  expect(m.version === version, `${file}: version ${m.version} should match the app version ${version}`);
  expect(m.repository === `https://github.com/${brand.repo}`, `${file}: repository should be https://github.com/${brand.repo}`);
}
expect(claude.description === portable.description, `${dir}: the two plugin.json descriptions should match`);

const claudeMarket = read('.claude-plugin/marketplace.json');
const entry = claudeMarket.plugins?.find((p) => p.name === slug);
expect(claudeMarket.name === slug, '.claude-plugin/marketplace.json: name should be the plugin name');
expect(entry?.source === `./${dir}`, `.claude-plugin/marketplace.json: source should be ./${dir}`);
expect(entry?.version === version, `.claude-plugin/marketplace.json: version ${entry?.version} should be ${version}`);

const agentsMarket = read('.agents/plugins/marketplace.json');
const agentsEntry = agentsMarket.plugins?.find((p) => p.name === slug);
expect(agentsEntry?.source?.path === `./${dir}`, `.agents/plugins/marketplace.json: source.path should be ./${dir}`);
expect(Boolean(agentsEntry?.policy?.installation && agentsEntry?.policy?.authentication && agentsEntry?.category), '.agents/plugins/marketplace.json: entry needs policy.installation, policy.authentication, and category');

const claudeMcp = read(`${dir}/.mcp.json`).mcpServers?.[server];
const portableMcp = read(`${dir}/mcp.json`).mcpServers?.[server];
expect(claudeMcp?.command === '${CLAUDE_PLUGIN_ROOT}/bin/flowship-mcp', `${dir}/.mcp.json: server "${server}" should run \${CLAUDE_PLUGIN_ROOT}/bin/flowship-mcp`);
expect(portableMcp?.type === 'stdio' && portableMcp?.command === './bin/flowship-mcp', `${dir}/mcp.json: server "${server}" should be stdio running ./bin/flowship-mcp`);

const launcher = join(repo, dir, 'bin', 'flowship-mcp');
const appBinary = `/Applications/${brand.name}.app/Contents/MacOS/flowship-mcp`;
expect((statSync(launcher).mode & 0o111) !== 0, `${dir}/bin/flowship-mcp must be executable`);
expect(readFileSync(launcher, 'utf8').includes(`exec ${appBinary} "$@"`), `${dir}/bin/flowship-mcp should exec ${appBinary}`);
expect(statSync(join(repo, dir, 'icon.png')).size > 0, `${dir}/icon.png is missing`);

if (problems.length) {
  console.error(`Plugin files are out of step:\n- ${problems.join('\n- ')}`);
  process.exit(1);
}
console.log(`Plugin files match ${brand.name} ${version} (server "${server}").`);
