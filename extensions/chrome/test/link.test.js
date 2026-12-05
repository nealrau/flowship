// The link to FlowShip: the native messaging port, MCP requests answered through it,
// the host's notes about the app, and the reconnecting when the port drops.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { HOST_NAME, createLink } from '../src/link.js';
import { createServer } from '../src/mcp.js';
import { createTools } from '../src/tools.js';
import { fakeChrome, tabWith } from './fake-chrome.js';

function make(options = {}) {
  const chrome = fakeChrome({ tabs: [tabWith(1, { title: 'Hello' }, { active: true })] });
  const server = createServer({ name: 'flowship-chrome', title: 'FlowShip for Chrome', version: '1', tools: createTools({ chrome, wait: async () => {} }) });
  const timers = [];
  const states = [];
  const link = createLink({ chrome, server, setTimer: (f, ms) => timers.push({ f, ms }) && timers.length, clearTimer: () => {}, onState: (s) => states.push(s), ...options });
  return { chrome, link, timers, states, port: () => chrome.runtime.ports.at(-1) };
}

const settle = () => new Promise((r) => setImmediate(r));

test('start opens the native port to the FlowShip host by name', () => {
  const { chrome, link, states } = make();
  link.start();
  assert.deepEqual(chrome.log[0], ['connectNative', HOST_NAME]);
  assert.equal(HOST_NAME, 'io.github.nealrau.flowship');
  assert.deepEqual(states, ['connecting']);
  link.start();
  assert.equal(chrome.runtime.ports.length, 1, 'a second start does not open a second port');
});

test('requests from FlowShip are answered on the same port, in order of their ids', async () => {
  const { link, port } = make();
  link.start();
  port().receive({ jsonrpc: '2.0', id: 1, method: 'initialize', params: { protocolVersion: '2025-06-18' } });
  port().receive({ jsonrpc: '2.0', method: 'notifications/initialized' });
  port().receive({ jsonrpc: '2.0', id: 2, method: 'tools/list' });
  port().receive({ jsonrpc: '2.0', id: 3, method: 'tools/call', params: { name: 'tabs', arguments: {} } });
  await settle();
  await settle();
  const sent = port().sent;
  assert.deepEqual(sent.map((m) => m.id).sort(), [1, 2, 3]);
  assert.equal(sent.find((m) => m.id === 1).result.serverInfo.name, 'flowship-chrome');
  assert.equal(sent.find((m) => m.id === 2).result.tools.length, 10);
  assert.match(sent.find((m) => m.id === 3).result.content[0].text, /\[tab 1\] Hello/);
  assert.ok(sent.every((m) => m.jsonrpc === '2.0'));
});

test('the host says whether FlowShip is there, and the link follows', () => {
  const { link, port, states } = make();
  link.start();
  port().receive({ jsonrpc: '2.0', method: 'flowship/link', params: { state: 'waiting' } });
  assert.equal(link.status().state, 'waiting');
  assert.match(link.status().text, /FlowShip is not open/);
  port().receive({ jsonrpc: '2.0', method: 'flowship/link', params: { state: 'connected' } });
  assert.equal(link.status().state, 'connected');
  assert.deepEqual(states, ['connecting', 'waiting', 'connected']);
  assert.equal(port().sent.length, 0, 'a note from the host is not answered');
});

test('a dropped port is retried on a timer, and a missing host says what to do', () => {
  const { chrome, link, port, timers, states } = make();
  link.start();
  chrome.runtime.lastError = { message: 'Specified native messaging host not found.' };
  port().drop();
  chrome.runtime.lastError = undefined;
  assert.equal(link.status().state, 'host-missing');
  assert.match(link.status().text, /Connect Chrome/);
  assert.equal(timers.length, 1);
  timers[0].f();
  assert.equal(chrome.runtime.ports.length, 2, 'the timer opens a new port');
  port().drop();
  assert.equal(link.status().state, 'closed');
  assert.deepEqual(states.slice(0, 3), ['connecting', 'host-missing', 'connecting']);
});

test('connectNative throwing is a missing host, not a crash', () => {
  const { chrome, link, timers } = make();
  chrome.runtime.failConnect = 'Invalid host name';
  link.start();
  assert.equal(link.status().state, 'host-missing');
  assert.equal(timers.length, 1);
});

test('ensure reconnects when down once the wait is over, and force skips the wait', () => {
  let clock = 0;
  const { chrome, link, port } = make({ now: () => clock });
  link.ensure();
  assert.equal(chrome.runtime.ports.length, 1);
  link.ensure();
  assert.equal(chrome.runtime.ports.length, 1, 'connected already: nothing to do');
  port().drop();
  link.ensure();
  assert.equal(chrome.runtime.ports.length, 1, 'too soon after a drop');
  clock = 5001;
  link.ensure();
  assert.equal(chrome.runtime.ports.length, 2, 'the wait is over');
  port().drop();
  link.ensure(true);
  assert.equal(chrome.runtime.ports.length, 3, 'the popup and the start of Chrome do not wait');
});

test('each failed try waits twice as long, up to five minutes, and a connection starts over', () => {
  const { link, port, timers } = make();
  link.start();
  for (let i = 0; i < 12; i++) {
    port().drop();
    timers.at(-1).f();
  }
  const waits = timers.map((t) => t.ms);
  assert.deepEqual(waits.slice(0, 6), [5000, 10000, 20000, 40000, 80000, 160000]);
  assert.equal(Math.max(...waits), 300000, 'never more than five minutes');
  port().receive({ jsonrpc: '2.0', method: 'flowship/link', params: { state: 'connected' } });
  port().drop();
  assert.equal(timers.at(-1).ms, 5000, 'connected once: the wait starts over');
});

test('a reply that arrives after the port closed is dropped quietly', async () => {
  const { link, port } = make();
  link.start();
  const first = port();
  first.receive({ jsonrpc: '2.0', id: 9, method: 'tools/call', params: { name: 'tabs', arguments: {} } });
  first.drop();
  await settle();
  await settle();
  assert.equal(first.sent.length, 0);
});

test('stop closes the port and the link stays down', () => {
  const { chrome, link, port } = make();
  link.start();
  const p = port();
  link.stop();
  assert.equal(p.closed, true);
  assert.equal(link.status().state, 'idle');
  assert.equal(chrome.runtime.ports.length, 1);
});

test('the popup shows why FlowShip is not answering, in the host\'s words', () => {
  const { link, port } = make();
  link.start();
  port().receive({ jsonrpc: '2.0', method: 'flowship/link', params: { state: 'waiting', message: 'FlowShip does not know this extension.' } });
  assert.match(link.status().text, /^FlowShip does not know this extension\. This connects by itself when it can\.$/);
  port().receive({ jsonrpc: '2.0', method: 'flowship/link', params: { state: 'connected' } });
  assert.equal(link.status().text, 'Connected to FlowShip.');
});
