// Premium on three providers: OpenRouter, Anthropic and OpenAI. Each gets only
// what it accepts and answers in the app's chat format; the use is spread by
// money spent; an account stays on its provider for 10 minutes; a provider that
// refuses before any model ran is skipped in the same request, costs nothing,
// and is left out for 5 minutes. Against local stand-ins; nothing reaches a
// provider.
//   node --test services/cloud/test/providers.test.mjs

import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { startAll, premiumAccount, authed } from './fakes.mjs';
import { ANTHROPIC_BREAKPOINTS, COOLDOWN_MS, STICKY_MS, feeOf, providerOrder, toAnthropic, toResponses } from '../src/providers.mjs';
import { costOf } from '../src/meter.mjs';

let env;
before(async () => {
  env = await startAll({}, { providers: 'all' });
});
after(async () => env.close());

const chat = (token, body) => fetch(`${env.url}/v1/chat/completions`, { method: 'POST', headers: authed(token), body: JSON.stringify(body) });
const accountOf = (token) => env.db.raw.prepare('SELECT account_id FROM sessions WHERE token_hash = ?').get(createHash('sha256').update(token).digest('hex')).account_id;
const month = () => new Date(env.clock.now()).toISOString().slice(0, 7);
const costs = () => env.db.providerCosts(month());
const lastPath = () => env.upstream.received.at(-1).path;
/** Makes `provider` the cheapest this month by charging the others. */
const cheapest = (provider) => {
  const top = Math.max(0, ...Object.values(costs())) + 10;
  for (const p of ['anthropic', 'openai', 'openrouter']) {
    const now = costs()[p] ?? 0;
    const want = p === provider ? top - 5 : top;
    if (want > now) env.db.statements.addProviderCost.run(month(), p, want - now);
  }
};

test('the order: the account’s provider while recent, else the cheapest this month, ties in a fixed order', () => {
  const available = ['anthropic', 'openai', 'openrouter'];
  assert.deepEqual(providerOrder({ available, now: 0 }), ['anthropic', 'openai', 'openrouter']);
  assert.deepEqual(providerOrder({ available, costs: { anthropic: 3, openai: 1, openrouter: 2 }, now: 0 }), ['openai', 'openrouter', 'anthropic']);
  const last = { provider: 'anthropic', at: 1000 };
  assert.deepEqual(providerOrder({ available, costs: { anthropic: 3, openai: 1 }, last, now: 1000 + STICKY_MS - 1 })[0], 'anthropic', 'sticky for 10 minutes');
  assert.deepEqual(providerOrder({ available, costs: { anthropic: 3, openai: 1, openrouter: 2 }, last, now: 1000 + STICKY_MS })[0], 'openai', 'then the cheapest');
  assert.deepEqual(providerOrder({ available: ['openai'], costs: {}, last, now: 1000 }), ['openai'], 'a provider left out is never sticky');
});

test('Anthropic gets its own Messages format: system on top, images, tool calls and results, cache markers kept, no sampling fields', () => {
  const forward = {
    model: '',
    messages: [
      { role: 'system', content: [{ type: 'text', text: 'Rules.', cache_control: { type: 'ephemeral' } }] },
      { role: 'user', content: [{ type: 'text', text: 'Look.' }, { type: 'image_url', image_url: { url: 'data:image/png;base64,AAAA' } }] },
      { role: 'assistant', content: null, tool_calls: [{ id: 'call_1', type: 'function', function: { name: 'click', arguments: '{"x":1}' } }] },
      { role: 'tool', tool_call_id: 'call_1', content: 'Clicked.' },
      { role: 'user', content: 'Next.' },
    ],
    tools: [{ type: 'function', function: { name: 'click', description: 'Click.', parameters: { type: 'object', properties: { x: { type: 'number' } } } } }],
    tool_choice: 'required',
    stop: 'END',
    temperature: 0.2,
    top_p: 0.9,
    top_k: 5,
    cache_control: { type: 'ephemeral' },
    max_tokens: 4096,
    stream: true,
  };
  const body = toAnthropic(forward, { model: 'claude-sonnet-5-5', maxTokens: 4096 });
  assert.deepEqual(body.system, [{ type: 'text', text: 'Rules.', cache_control: { type: 'ephemeral' } }]);
  assert.deepEqual(body.messages[0], { role: 'user', content: [{ type: 'text', text: 'Look.' }, { type: 'image', source: { type: 'base64', media_type: 'image/png', data: 'AAAA' } }] });
  assert.deepEqual(body.messages[1], { role: 'assistant', content: [{ type: 'tool_use', id: 'call_1', name: 'click', input: { x: 1 } }] });
  assert.deepEqual(body.messages[2], { role: 'user', content: [{ type: 'tool_result', tool_use_id: 'call_1', content: 'Clicked.' }, { type: 'text', text: 'Next.' }] }, 'a result and the next words are one user turn');
  assert.deepEqual(body.tools, [{ name: 'click', description: 'Click.', input_schema: { type: 'object', properties: { x: { type: 'number' } } } }]);
  assert.deepEqual(body.tool_choice, { type: 'any' });
  assert.deepEqual(body.stop_sequences, ['END']);
  assert.deepEqual(body.cache_control, { type: 'ephemeral' }, 'automatic caching of the conversation, as the app asks');
  assert.equal(body.max_tokens, 4096);
  assert.equal(body.stream, true);
  for (const k of ['temperature', 'top_p', 'top_k', 'model_provider', 'provider', 'stream_options']) assert.ok(!(k in body), k);
  // At most four cache markers: the earliest are kept.
  const many = { ...forward, messages: Array.from({ length: 6 }, (_, i) => ({ role: i % 2 ? 'assistant' : 'user', content: [{ type: 'text', text: `t${i}`, cache_control: { type: 'ephemeral' } }] })) };
  const limited = toAnthropic(many, { model: 'm', maxTokens: 10 });
  const marks = JSON.stringify(limited).split('"cache_control"').length - 1;
  assert.equal(marks, ANTHROPIC_BREAKPOINTS);
  assert.ok(limited.messages[0].content[0].cache_control, 'the first one stays');
});

test('OpenAI gets the Responses format: no cache markers, no sampling fields, nothing stored, its own output cap and effort', () => {
  const forward = {
    model: '',
    messages: [
      { role: 'system', content: [{ type: 'text', text: 'Rules.', cache_control: { type: 'ephemeral' } }] },
      { role: 'user', content: [{ type: 'text', text: 'Look.' }, { type: 'image_url', image_url: { url: 'data:image/png;base64,AAAA' } }] },
      { role: 'assistant', content: 'Clicking.', tool_calls: [{ id: 'call_1', type: 'function', function: { name: 'click', arguments: '{"x":1}' } }] },
      { role: 'tool', tool_call_id: 'call_1', content: 'Clicked.' },
    ],
    tools: [{ type: 'function', function: { name: 'click', parameters: { type: 'object' } }, cache_control: { type: 'ephemeral' } }],
    tool_choice: { type: 'function', function: { name: 'click' } },
    temperature: 0.2,
    top_k: 5,
    stop: ['x'],
    cache_control: { type: 'ephemeral' },
    stream: true,
  };
  const body = toResponses(forward, { model: 'gpt-6.2-sol', maxTokens: 4096, effort: 'low', cacheKey: 'k' });
  assert.deepEqual(body.input, [
    { role: 'system', content: [{ type: 'input_text', text: 'Rules.' }] },
    { role: 'user', content: [{ type: 'input_text', text: 'Look.' }, { type: 'input_image', image_url: 'data:image/png;base64,AAAA', detail: 'auto' }] },
    { role: 'assistant', content: [{ type: 'output_text', text: 'Clicking.' }] },
    { type: 'function_call', call_id: 'call_1', name: 'click', arguments: '{"x":1}' },
    { type: 'function_call_output', call_id: 'call_1', output: 'Clicked.' },
  ]);
  assert.deepEqual(body.tools, [{ type: 'function', name: 'click', parameters: { type: 'object' }, strict: false }]);
  assert.deepEqual(body.tool_choice, { type: 'function', name: 'click' });
  assert.equal(body.max_output_tokens, 4096);
  assert.deepEqual(body.reasoning, { effort: 'low' });
  assert.equal(body.store, false);
  assert.equal(body.prompt_cache_key, 'k');
  assert.doesNotMatch(JSON.stringify(body), /cache_control|temperature|top_k|"stop"|max_tokens/);
});

test('a request goes to the cheapest provider, answers in the chat format, and names the real model and company', async () => {
  const token = await premiumAccount(env, 'spread-1');
  cheapest('openai');
  const res = await chat(token, { model: 'flow-flagship', messages: [{ role: 'user', content: 'Hi' }], provider: { order: ['anthropic'] }, models: ['x'] });
  assert.equal(res.status, 200);
  assert.equal(lastPath(), '/responses', 'the caller cannot pick the provider');
  assert.equal(res.headers.get('x-flowship-tier'), 'strong');
  assert.equal(res.headers.get('x-flowship-model'), 'GPT-6.2 Sol');
  assert.equal(res.headers.get('x-flowship-provider'), 'OpenAI');
  assert.equal(res.headers.get('x-flow-model'), 'gpt-6.2-sol');
  const out = await res.json();
  assert.equal(out.object, 'chat.completion');
  assert.equal(out.choices[0].message.content, 'Done.');
  const sent = JSON.parse(env.upstream.received.at(-1).text);
  assert.equal(sent.model, 'gpt-6.2-sol');
  assert.equal(env.upstream.received.at(-1).auth, 'Bearer openai-test-key');

  // Clipper is never served by a stronger model, on any provider.
  cheapest('anthropic');
  env.clock.advance(STICKY_MS);
  const fast = await chat(token, { model: 'flow-clipper', messages: [{ role: 'user', content: 'Hi' }] });
  await fast.arrayBuffer();
  assert.equal(lastPath(), '/messages');
  assert.equal(fast.headers.get('x-flowship-model'), 'Claude Haiku 5.5');
  assert.equal(JSON.parse(env.upstream.received.at(-1).text).model, 'claude-haiku-5-5');
});

test('each request is metered at the serving model’s prices; its provider’s month grows by what it is paid, with its fee', async () => {
  const token = await premiumAccount(env, 'spread-meter');
  const id = accountOf(token);
  cheapest('anthropic');
  env.upstream.anthropicUsage = { input_tokens: 500, cache_read_input_tokens: 3000, cache_creation_input_tokens: 200, output_tokens: 100 };
  try {
    const before = costs().anthropic;
    const res = await chat(token, { model: 'flow-clipper', messages: [{ role: 'user', content: 'Hi' }] });
    const out = await res.json();
    assert.deepEqual(out.usage, { prompt_tokens: 3700, completion_tokens: 100, total_tokens: 3800, prompt_tokens_details: { cached_tokens: 3000, cache_write_tokens: 200 } });
    const row = env.db.usageFor(id).at(-1);
    const expected = costOf(env.snapshot, 'claude-haiku-5-5', { prompt: 3700, cached: 3000, written: 200, completion: 100, reported: null });
    assert.ok(Math.abs(row.cost_usd - expected) < 1e-12, `${row.cost_usd} vs ${expected}`);
    assert.ok(Math.abs(costs().anthropic - before - expected) < 1e-12, 'Anthropic adds no fee');
  } finally {
    delete env.upstream.anthropicUsage;
  }
  // Through OpenRouter, the provider's month counts its 5.5 percent fee.
  const other = await premiumAccount(env, 'spread-meter-or');
  cheapest('openrouter');
  const before = costs().openrouter;
  const res = await chat(other, { model: 'flow-clipper', messages: [{ role: 'user', content: 'Hi' }] });
  await res.arrayBuffer();
  assert.equal(lastPath(), '/chat/completions');
  const row = env.db.usageFor(accountOf(other)).at(-1);
  assert.ok(Math.abs(costs().openrouter - before - row.cost_usd * (1 + feeOf(env.snapshot, 'openrouter'))) < 1e-12);
});

test('an account stays on its provider for 10 minutes, then goes to the cheapest', async () => {
  const token = await premiumAccount(env, 'sticky-1');
  cheapest('openai');
  await (await chat(token, { model: 'flow-clipper', messages: [{ role: 'user', content: 'one' }] })).arrayBuffer();
  assert.equal(lastPath(), '/responses');
  cheapest('anthropic');
  env.clock.advance(STICKY_MS - 1000);
  await (await chat(token, { model: 'flow-clipper', messages: [{ role: 'user', content: 'two' }] })).arrayBuffer();
  assert.equal(lastPath(), '/responses', 'a task keeps its provider while its last request is recent');
  env.clock.advance(STICKY_MS);
  await (await chat(token, { model: 'flow-clipper', messages: [{ role: 'user', content: 'three' }] })).arrayBuffer();
  assert.equal(lastPath(), '/messages', 'after 10 quiet minutes it goes to the cheapest');
});

test('a provider that refuses before any model ran is skipped in the same request, costs nothing, and is left out for 5 minutes', async () => {
  const token = await premiumAccount(env, 'failover-1');
  const id = accountOf(token);
  env.clock.advance(COOLDOWN_MS); // nothing left out from an earlier test
  cheapest('anthropic');
  env.upstream.statusOf = { messages: 402 };
  try {
    const seen = env.upstream.received.length;
    const res = await chat(token, { model: 'flow-clipper', messages: [{ role: 'user', content: 'Hi' }] });
    assert.equal(res.status, 200);
    await res.arrayBuffer();
    const paths = env.upstream.received.slice(seen).map((r) => r.path);
    assert.deepEqual(paths, ['/messages', '/responses'], 'Anthropic refused; OpenAI (next cheapest) answered');
    assert.equal(res.headers.get('x-flowship-provider'), 'OpenAI');
    const rows = env.db.usageFor(id);
    const expected = costOf(env.snapshot, 'gpt-6-luna', { prompt: 1200, cached: 0, written: 0, completion: 150, reported: null });
    assert.equal(rows.at(-1).requests, 1, 'one request');
    assert.ok(Math.abs(rows.at(-1).cost_usd - expected) < 1e-12, 'only the answer is charged');

    // Left out for 5 minutes: a new account that would go to Anthropic goes elsewhere.
    const next = await premiumAccount(env, 'failover-2');
    env.upstream.statusOf = {};
    cheapest('anthropic');
    const seen2 = env.upstream.received.length;
    await (await chat(next, { model: 'flow-clipper', messages: [{ role: 'user', content: 'Hi' }] })).arrayBuffer();
    assert.ok(!env.upstream.received.slice(seen2).some((r) => r.path === '/messages'), 'Anthropic is left out');
    env.clock.advance(COOLDOWN_MS + STICKY_MS);
    cheapest('anthropic');
    await (await chat(next, { model: 'flow-clipper', messages: [{ role: 'user', content: 'Hi' }] })).arrayBuffer();
    assert.equal(lastPath(), '/messages', 'after 5 minutes it is tried again');
  } finally {
    env.upstream.statusOf = {};
  }
});

test('when every provider refuses, the answer is a plain 502 and nothing is charged', async () => {
  const token = await premiumAccount(env, 'failover-all');
  const id = accountOf(token);
  env.clock.advance(COOLDOWN_MS);
  env.upstream.status = 429;
  try {
    const res = await chat(token, { model: 'flow-flagship', messages: [{ role: 'user', content: 'Hi' }] });
    assert.equal(res.status, 502);
    const body = await res.json();
    assert.equal(body.error.code, 'model_service');
    assert.doesNotMatch(JSON.stringify(body), /sk-or|credits/);
    assert.equal(env.db.usageFor(id).at(-1).cost_usd, 0);
  } finally {
    env.upstream.status = 200;
    env.clock.advance(COOLDOWN_MS);
  }
});

test('streams from Anthropic and OpenAI come back as chat chunks with the tool call and the usage, and are metered', async () => {
  for (const [provider, path, model] of [
    ['anthropic', '/messages', 'claude-haiku-5-5'],
    ['openai', '/responses', 'gpt-6-luna'],
  ]) {
    const token = await premiumAccount(env, `stream-${provider}`);
    cheapest(provider);
    const res = await chat(token, { model: 'flow-clipper', stream: true, messages: [{ role: 'user', content: 'Hi' }], tools: [{ type: 'function', function: { name: 'click', parameters: { type: 'object' } } }] });
    assert.equal(res.status, 200);
    assert.match(res.headers.get('content-type'), /text\/event-stream/);
    const text = await res.text();
    assert.equal(lastPath(), path);
    const chunks = text
      .split('\n\n')
      .filter((b) => b.startsWith('data: ') && !b.includes('[DONE]'))
      .map((b) => JSON.parse(b.slice(6)));
    const words = chunks.map((c) => c.choices?.[0]?.delta?.content ?? '').join('');
    const args = chunks.map((c) => c.choices?.[0]?.delta?.tool_calls?.[0]?.function?.arguments ?? '').join('');
    const name = chunks.map((c) => c.choices?.[0]?.delta?.tool_calls?.[0]?.function?.name).find(Boolean);
    assert.equal(words, 'Hi', provider);
    assert.equal(name, 'click', provider);
    assert.deepEqual(JSON.parse(args), { x: 1 }, provider);
    assert.equal(chunks.find((c) => c.choices?.[0]?.finish_reason)?.choices[0].finish_reason, 'tool_calls', provider);
    assert.equal(chunks.at(-1).usage.prompt_tokens, 1200, provider);
    assert.match(text, /data: \[DONE\]\n\n$/);
    const row = env.db.usageFor(accountOf(token)).at(-1);
    const expected = costOf(env.snapshot, model, { prompt: 1200, cached: 0, written: 0, completion: 150, reported: null });
    assert.ok(Math.abs(row.cost_usd - expected) < 1e-12, `${provider}: ${row.cost_usd} vs ${expected}`);
  }
});

test('the remote store carries the spread: the month’s costs and the last provider come with the session, and settle records them', async () => {
  const e = await startAll({}, { providers: 'all', storage: 'remote' });
  try {
    const token = await premiumAccount(e, 'remote-spread');
    const res = await fetch(`${e.url}/v1/chat/completions`, { method: 'POST', headers: authed(token), body: JSON.stringify({ model: 'flow-clipper', messages: [{ role: 'user', content: 'Hi' }] }) });
    assert.equal(res.status, 200);
    await res.arrayBuffer();
    const m = new Date(e.clock.now()).toISOString().slice(0, 7);
    assert.ok(e.db.providerCosts(m).anthropic > 0, 'the cost reached the store through the door');
    const id = e.db.raw.prepare('SELECT account_id FROM sessions WHERE token_hash = ?').get(createHash('sha256').update(token).digest('hex')).account_id;
    assert.equal(e.db.accountProvider(id).provider, 'anthropic');
    const state = await e.store.sessionState(createHash('sha256').update(token).digest('hex'), m);
    assert.equal(state.provider.provider, 'anthropic');
    assert.ok(state.providerCosts.anthropic > 0);
  } finally {
    await e.close();
  }
});
