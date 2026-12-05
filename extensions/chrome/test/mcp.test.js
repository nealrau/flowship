// The extension as an MCP server: initialize, tools/list, tools/call, and the errors,
// answered for each JSON-RPC message the way FlowShip (the client) sends them.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { createServer, ok, problem } from '../src/mcp.js';
import { createTools } from '../src/tools.js';
import { fakeChrome, tabWith } from './fake-chrome.js';

function server(chrome = fakeChrome({ tabs: [tabWith(1, { title: 'Hello' }, { active: true })] })) {
  return createServer({ name: 'flowship-chrome', title: 'FlowShip for Chrome', version: '1.2.3', tools: createTools({ chrome, wait: async () => {} }) });
}

const call = (id, name, args) => ({ jsonrpc: '2.0', id, method: 'tools/call', params: { name, arguments: args } });

test('initialize answers with the protocol version, capabilities, and who this is', async () => {
  const s = server();
  const r = await s.handle({ jsonrpc: '2.0', id: 1, method: 'initialize', params: { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'flowship', version: '0.1' } } });
  assert.equal(r.id, 1);
  assert.equal(r.result.protocolVersion, '2025-06-18');
  assert.ok(r.result.capabilities.tools);
  assert.equal(r.result.serverInfo.name, 'flowship-chrome');
  assert.equal(r.result.serverInfo.version, '1.2.3');
  // An unknown revision gets the newest one this server speaks, and the client decides.
  const newer = await s.handle({ jsonrpc: '2.0', id: 2, method: 'initialize', params: { protocolVersion: '2099-01-01' } });
  assert.equal(newer.result.protocolVersion, '2025-11-25');
  const bad = await s.handle({ jsonrpc: '2.0', id: 3, method: 'initialize', params: {} });
  assert.equal(bad.error.code, -32602);
  // The initialized notification and ping.
  assert.equal(await s.handle({ jsonrpc: '2.0', method: 'notifications/initialized' }), null);
  assert.deepEqual((await s.handle({ jsonrpc: '2.0', id: 4, method: 'ping' })).result, {});
});

test('tools/list names every tool with a schema, and the browser tools are all there', async () => {
  const r = await server().handle({ jsonrpc: '2.0', id: 1, method: 'tools/list' });
  const names = r.result.tools.map((t) => t.name);
  assert.deepEqual(names, ['tabs', 'read', 'describe', 'click', 'type', 'choose', 'scroll', 'open', 'go', 'close']);
  for (const tool of r.result.tools) {
    assert.equal(tool.inputSchema.type, 'object', tool.name);
    assert.equal(tool.inputSchema.additionalProperties, false, tool.name);
    assert.ok(tool.description.length > 20 && tool.title, tool.name);
    assert.equal(typeof tool.annotations.readOnlyHint, 'boolean', tool.name);
    assert.ok(!/[—\u{1F300}-\u{1FAFF}]/u.test(tool.description), `${tool.name}: no em dash or emoji`);
  }
  const readOnly = r.result.tools.filter((t) => t.annotations.readOnlyHint).map((t) => t.name);
  assert.deepEqual(readOnly, ['tabs', 'read', 'describe']);
});

test('tools/call runs a tool and returns text and data', async () => {
  const r = await server().handle(call(7, 'tabs', {}));
  assert.equal(r.id, 7);
  assert.equal(r.result.isError, undefined);
  assert.match(r.result.content[0].text, /1 tab:\n\[tab 1\] Hello/);
  assert.equal(r.result.structuredContent.tabs[0].id, 1);
});

test('a bad call is an error the model can fix, or a JSON-RPC error when the call itself is wrong', async () => {
  const s = server();
  const missing = await s.handle(call(1, 'read', { tab: 'one' }));
  assert.equal(missing.result.isError, true);
  assert.match(missing.result.content[0].text, /"tab" must be a whole number/);
  const extra = await s.handle(call(2, 'tabs', { nope: 1 }));
  assert.match(extra.result.content[0].text, /not a known argument/);
  const required = await s.handle(call(3, 'click', {}));
  assert.match(required.result.content[0].text, /"element" is required/);
  const choice = await s.handle(call(4, 'go', { action: 'sideways' }));
  assert.match(choice.result.content[0].text, /must be one of back, forward, reload/);
  const unknown = await s.handle(call(5, 'rm_rf', {}));
  assert.equal(unknown.error.code, -32602);
  const method = await s.handle({ jsonrpc: '2.0', id: 6, method: 'resources/list' });
  assert.equal(method.error.code, -32601);
  const params = await s.handle({ jsonrpc: '2.0', id: 8, method: 'tools/call', params: { name: 'tabs', arguments: [] } });
  assert.equal(params.error.code, -32602);
});

test('junk input gets JSON-RPC errors and never throws', async () => {
  const s = server();
  assert.equal((await s.handleText('{nope')).error.code, -32700);
  assert.equal((await s.handle([])).error.code, -32600);
  assert.equal((await s.handle(null)).error.code, -32600);
  assert.equal((await s.handle({ jsonrpc: '2.0', id: 1 })).error.code, -32600);
  // A reply to a request this server never made is ignored.
  assert.equal(await s.handle({ jsonrpc: '2.0', id: 1, result: {} }), null);
  // A tool that throws becomes a tool error.
  const boom = createServer({ name: 'x', title: 'x', version: '1', tools: [{ name: 'boom', inputSchema: { type: 'object', properties: {} }, run: async () => { throw new Error('bang'); } }] });
  const r = await boom.handle(call(1, 'boom', {}));
  assert.equal(r.result.isError, true);
  assert.match(r.result.content[0].text, /bang/);
});

test('ok and problem build tool results', () => {
  assert.deepEqual(ok('Done.', { a: 1 }), { content: [{ type: 'text', text: 'Done.' }], structuredContent: { a: 1 } });
  assert.deepEqual(problem('blocked', 'No.'), { content: [{ type: 'text', text: 'No.' }], structuredContent: { code: 'blocked' }, isError: true });
});
