// Premium's model providers: OpenRouter, Anthropic and OpenAI. The app sends
// OpenAI's chat format; each provider gets only what it accepts, and its answer
// goes back to the app in that same chat format, streamed or whole.
//
//   OpenRouter  /chat/completions as sent (byte for byte, so prompt caches stay
//               warm), pinned to Anthropic. Its 5.5 percent credit fee counts.
//   Anthropic   the Messages API (/messages): its OpenAI-compatible endpoint has
//               no prompt caching and reports no cache counts (read 2026-12-04,
//               platform.claude.com/docs/en/cli-sdks-libraries/libraries/openai-sdk).
//   OpenAI      the Responses API (/responses): GPT-6.2 models call tools only
//               there (developers.openai.com/api/docs/guides/latest-model.md,
//               read 2026-12-04). It is asked to store nothing (store: false).
//
// The service adds no prompt text. It never keeps or logs what is sent or
// answered: only the counts in the usage.

import { createHash } from 'node:crypto';
import { PROVIDERS } from './config.mjs';

/** How long an account stays on the provider of its last request (a task keeps one provider; caches stay warm). */
export const STICKY_MS = 10 * 60_000;
/** How long a provider that refused before any model ran is left out. */
export const COOLDOWN_MS = 5 * 60_000;
/** The Anthropic API version every request names (platform.claude.com/docs/en/api/versioning, read 2026-12-04). */
export const ANTHROPIC_VERSION = '2023-06-01';
/** OpenAI reasoning effort per tier, strongest first: GPT-6.2 Sol refuses none; GPT-6 Luna calls tools at none. */
export const OPENAI_EFFORT = ['low', 'none'];
/** Anthropic takes at most this many cache breakpoints in one request. */
export const ANTHROPIC_BREAKPOINTS = 4;

/** The fee a provider adds on top of the model prices (OpenRouter: 5.5 percent on credit purchases). */
export function feeOf(snapshot, provider) {
  const fee = snapshot.providers?.[provider]?.feePercent;
  if (typeof fee === 'number') return fee;
  return provider === 'openrouter' ? (snapshot.upstream?.creditFeePercent ?? 0) : 0;
}

/**
 * The providers to try, in order: the account's provider while its last
 * request was less than STICKY_MS ago, then the rest by this month's cost,
 * lowest first (ties in PROVIDERS order). `available` are the providers whose
 * key is set and that are not left out.
 */
export function providerOrder({ available, costs = {}, last = null, now }) {
  const byCost = [...available].sort((a, b) => (Number(costs[a]) || 0) - (Number(costs[b]) || 0) || PROVIDERS.indexOf(a) - PROVIDERS.indexOf(b));
  if (last && available.includes(last.provider) && now - Number(last.at) < STICKY_MS) return [last.provider, ...byCost.filter((p) => p !== last.provider)];
  return byCost;
}

/* ------------------------------------------------------------ shared */

const isObject = (v) => Boolean(v) && typeof v === 'object' && !Array.isArray(v);
const textOf = (content) =>
  typeof content === 'string'
    ? content
    : Array.isArray(content)
      ? content
          .filter((p) => isObject(p) && typeof p.text === 'string')
          .map((p) => p.text)
          .join('')
      : '';
const parseArgs = (s) => {
  if (isObject(s)) return s;
  try {
    const v = JSON.parse(String(s ?? '') || '{}');
    return isObject(v) ? v : {};
  } catch {
    return {};
  }
};
/** A data URL's media type and base64 data, or null. */
const dataUrl = (url) => {
  const m = /^data:([^;,]+);base64,(.*)$/s.exec(String(url ?? ''));
  return m ? { mediaType: m[1], data: m[2] } : null;
};
const sse = (obj) => `data: ${JSON.stringify(obj)}\n\n`;

/** Reads Server-Sent Events from text as it arrives: push(text) returns the data of each whole event. */
function eventReader() {
  let pending = '';
  return (text) => {
    pending += text.replace(/\r\n/g, '\n');
    const out = [];
    let at;
    while ((at = pending.indexOf('\n\n')) >= 0) {
      const block = pending.slice(0, at);
      pending = pending.slice(at + 2);
      const data = block
        .split('\n')
        .filter((l) => l.startsWith('data:'))
        .map((l) => l.slice(5).replace(/^ /, ''))
        .join('\n');
      if (data) out.push(data);
    }
    return out;
  };
}

/** OpenAI chat-format usage, with the cache counts the meter reads (meter.mjs, readUsage). */
const chatUsage = ({ prompt, completion, cached, written }) => ({
  prompt_tokens: prompt,
  completion_tokens: completion,
  total_tokens: prompt + completion,
  prompt_tokens_details: { cached_tokens: cached, cache_write_tokens: written },
});

/** A streamed chat reply, as the app reads it: chunks, a finish, the usage, then [DONE]. */
function chatChunks(id, model) {
  const created = Math.floor(Date.now() / 1000);
  const chunk = (delta, finish = null) => sse({ id, object: 'chat.completion.chunk', created, model, choices: [{ index: 0, delta, finish_reason: finish }] });
  return {
    chunk,
    end: (finish, usage) => chunk({}, finish) + sse({ id, object: 'chat.completion.chunk', created, model, choices: [], usage }) + 'data: [DONE]\n\n',
    error: (message) => `${sse({ error: { type: 'upstream', code: 'model_service', message } })}data: [DONE]\n\n`,
  };
}

/* ------------------------------------------------------------ OpenRouter */

const openrouter = {
  request(forward, { model, pin, apiKey, baseUrl }) {
    const body = { ...forward, model };
    if (pin) body.provider = pin;
    return { url: `${baseUrl}/chat/completions`, headers: { authorization: `Bearer ${apiKey}`, 'content-type': 'application/json', 'x-title': 'FlowShip' }, body };
  },
  // Its answers are already the app's format: passed through as they come.
  json: null,
  stream: null,
};

/* ------------------------------------------------------------ Anthropic */

/** Anthropic content blocks for an OpenAI message content (text and images; cache_control kept). */
function anthropicBlocks(content) {
  if (typeof content === 'string') return content ? [{ type: 'text', text: content }] : [];
  if (!Array.isArray(content)) return [];
  const out = [];
  for (const part of content) {
    if (!isObject(part)) continue;
    const cc = part.cache_control ? { cache_control: part.cache_control } : {};
    if (part.type === 'image_url' && isObject(part.image_url)) {
      const d = dataUrl(part.image_url.url);
      out.push({ type: 'image', source: d ? { type: 'base64', media_type: d.mediaType, data: d.data } : { type: 'url', url: String(part.image_url.url) }, ...cc });
    } else if (part.type === 'image' && isObject(part.source)) {
      out.push({ type: 'image', source: part.source, ...cc });
    } else if (typeof part.text === 'string') {
      if (part.text) out.push({ type: 'text', text: part.text, ...cc });
    } else {
      // Anything else the app might send is passed as its text, never dropped in silence.
      out.push({ type: 'text', text: JSON.stringify(part), ...cc });
    }
  }
  return out;
}

/** Keeps at most ANTHROPIC_BREAKPOINTS cache markers: the earliest (the stable prefix) first. */
function limitBreakpoints(body) {
  const places = [];
  for (const t of body.tools ?? []) if (t.cache_control) places.push(t);
  for (const b of Array.isArray(body.system) ? body.system : []) if (b.cache_control) places.push(b);
  for (const m of body.messages) for (const b of m.content) if (b.cache_control) places.push(b);
  const room = ANTHROPIC_BREAKPOINTS - (body.cache_control ? 1 : 0);
  for (const b of places.slice(Math.max(0, room))) delete b.cache_control;
}

/** The OpenAI chat request as an Anthropic Messages request. */
export function toAnthropic(forward, { model, maxTokens }) {
  const system = [];
  const messages = [];
  const add = (role, blocks) => {
    if (!blocks.length) return;
    const last = messages.at(-1);
    if (last && last.role === role) last.content.push(...blocks);
    else messages.push({ role, content: [...blocks] });
  };
  for (const m of forward.messages ?? []) {
    if (!isObject(m)) continue;
    const blocks = anthropicBlocks(m.content);
    if (m.cache_control && blocks.length) blocks.at(-1).cache_control = m.cache_control;
    if (m.role === 'system' || m.role === 'developer') system.push(...blocks.filter((b) => b.type === 'text'));
    else if (m.role === 'assistant') {
      const calls = (Array.isArray(m.tool_calls) ? m.tool_calls : []).map((c) => ({ type: 'tool_use', id: String(c.id ?? ''), name: String(c.function?.name ?? ''), input: parseArgs(c.function?.arguments) }));
      add('assistant', [...blocks.filter((b) => b.type === 'text'), ...calls]);
    } else if (m.role === 'tool') {
      const result = typeof m.content === 'string' ? m.content : blocks.filter((b) => b.type === 'text' || b.type === 'image').map(({ cache_control, ...b }) => b);
      add('user', [{ type: 'tool_result', tool_use_id: String(m.tool_call_id ?? ''), content: result, ...(m.cache_control ? { cache_control: m.cache_control } : {}) }]);
    } else add('user', blocks);
  }
  const body = { model, max_tokens: maxTokens };
  if (system.length) body.system = system;
  body.messages = messages;
  if (Array.isArray(forward.tools) && forward.tools.length) {
    body.tools = forward.tools.map((t) => ({
      name: t.function?.name,
      ...(t.function?.description ? { description: t.function.description } : {}),
      input_schema: t.function?.parameters ?? { type: 'object', properties: {} },
      ...(t.cache_control ? { cache_control: t.cache_control } : {}),
    }));
  }
  const choice = forward.tool_choice;
  let toolChoice = null;
  if (choice === 'auto') toolChoice = { type: 'auto' };
  else if (choice === 'none') toolChoice = { type: 'none' };
  else if (choice === 'required') toolChoice = { type: 'any' };
  else if (isObject(choice) && choice.function?.name) toolChoice = { type: 'tool', name: choice.function.name };
  if (forward.parallel_tool_calls === false && body.tools) toolChoice = { ...(toolChoice ?? { type: 'auto' }), disable_parallel_tool_use: true };
  if (toolChoice && body.tools) body.tool_choice = toolChoice;
  if (forward.stop) body.stop_sequences = Array.isArray(forward.stop) ? forward.stop : [forward.stop];
  // Automatic caching of the growing conversation, as the app asks for it.
  if (forward.cache_control) body.cache_control = forward.cache_control;
  if (forward.stream) body.stream = true;
  // Sampling fields are left out: Claude 5.5 models refuse them (platform.claude.com, read 2026-12-04).
  limitBreakpoints(body);
  return body;
}

const ANTHROPIC_FINISH = { end_turn: 'stop', stop_sequence: 'stop', pause_turn: 'stop', tool_use: 'tool_calls', max_tokens: 'length', model_context_window_exceeded: 'length', refusal: 'content_filter' };
const anthropicCounts = (u = {}) => {
  const cached = Number(u.cache_read_input_tokens) || 0;
  const written = Number(u.cache_creation_input_tokens) || 0;
  return { prompt: (Number(u.input_tokens) || 0) + cached + written, completion: Number(u.output_tokens) || 0, cached, written };
};

/** An Anthropic message as an OpenAI chat completion. */
export function fromAnthropic(msg, model) {
  const text = (msg.content ?? []).filter((b) => b.type === 'text').map((b) => b.text).join('');
  const calls = (msg.content ?? []).filter((b) => b.type === 'tool_use').map((b) => ({ id: b.id, type: 'function', function: { name: b.name, arguments: JSON.stringify(b.input ?? {}) } }));
  const message = { role: 'assistant', content: text || null };
  if (calls.length) message.tool_calls = calls;
  return { id: msg.id, object: 'chat.completion', created: Math.floor(Date.now() / 1000), model, choices: [{ index: 0, message, finish_reason: ANTHROPIC_FINISH[msg.stop_reason] ?? 'stop' }], usage: chatUsage(anthropicCounts(msg.usage)) };
}

/** Turns Anthropic's stream into the chat format, event by event. */
function anthropicStream(model) {
  const read = eventReader();
  let out = chatChunks('msg', model);
  const usage = {};
  const tools = new Map(); // content block index -> tool call index
  let finish = 'stop';
  let done = false;
  const take = (u) => {
    for (const k of ['input_tokens', 'output_tokens', 'cache_read_input_tokens', 'cache_creation_input_tokens']) if (typeof u?.[k] === 'number') usage[k] = u[k];
  };
  return (text) => {
    let emit = '';
    for (const data of read(text)) {
      if (done) break;
      let e;
      try {
        e = JSON.parse(data);
      } catch {
        continue;
      }
      if (e.type === 'message_start') {
        out = chatChunks(e.message?.id ?? 'msg', model);
        take(e.message?.usage);
        emit += out.chunk({ role: 'assistant', content: '' });
      } else if (e.type === 'content_block_start' && e.content_block?.type === 'tool_use') {
        const k = tools.size;
        tools.set(e.index, k);
        emit += out.chunk({ tool_calls: [{ index: k, id: e.content_block.id, type: 'function', function: { name: e.content_block.name, arguments: '' } }] });
      } else if (e.type === 'content_block_start' && e.content_block?.type === 'text' && e.content_block.text) {
        emit += out.chunk({ content: e.content_block.text });
      } else if (e.type === 'content_block_delta' && e.delta?.type === 'text_delta') {
        emit += out.chunk({ content: e.delta.text });
      } else if (e.type === 'content_block_delta' && e.delta?.type === 'input_json_delta' && tools.has(e.index)) {
        emit += out.chunk({ tool_calls: [{ index: tools.get(e.index), function: { arguments: e.delta.partial_json ?? '' } }] });
      } else if (e.type === 'message_delta') {
        if (e.delta?.stop_reason) finish = ANTHROPIC_FINISH[e.delta.stop_reason] ?? 'stop';
        take(e.usage);
      } else if (e.type === 'message_stop') {
        emit += out.end(finish, chatUsage(anthropicCounts(usage)));
        done = true;
      } else if (e.type === 'error') {
        // The provider's own words stay out of the answer: they can name its account.
        emit += out.error('The model service stopped this answer. Try again.');
        done = true;
      }
    }
    return emit;
  };
}

const anthropic = {
  request(forward, { model, maxTokens, apiKey, baseUrl }) {
    return { url: `${baseUrl}/messages`, headers: { 'x-api-key': apiKey, 'anthropic-version': ANTHROPIC_VERSION, 'content-type': 'application/json' }, body: toAnthropic(forward, { model, maxTokens }) };
  },
  json: (text, model) => JSON.stringify(fromAnthropic(JSON.parse(text), model)),
  stream: anthropicStream,
};

/* ------------------------------------------------------------ OpenAI */

/** Responses API content parts for an OpenAI chat content. */
function responseParts(content, kind) {
  const text = kind === 'output' ? 'output_text' : 'input_text';
  if (typeof content === 'string') return content ? [{ type: text, text: content }] : [];
  if (!Array.isArray(content)) return [];
  const out = [];
  for (const part of content) {
    if (!isObject(part)) continue;
    if (part.type === 'image_url' && isObject(part.image_url) && kind !== 'output') out.push({ type: 'input_image', image_url: String(part.image_url.url), detail: part.image_url.detail ?? 'auto' });
    else if (part.type === 'image' && isObject(part.source) && kind !== 'output') {
      const url = part.source.type === 'base64' ? `data:${part.source.media_type};base64,${part.source.data}` : String(part.source.url);
      out.push({ type: 'input_image', image_url: url, detail: 'auto' });
    } else if (typeof part.text === 'string') {
      if (part.text) out.push({ type: text, text: part.text });
    } else out.push({ type: text, text: JSON.stringify(part) });
  }
  return out;
}

/** The OpenAI chat request as a Responses request. `cacheKey` keeps one account's requests on one cache. */
export function toResponses(forward, { model, maxTokens, effort, cacheKey }) {
  const input = [];
  for (const m of forward.messages ?? []) {
    if (!isObject(m)) continue;
    if (m.role === 'assistant') {
      const parts = responseParts(m.content, 'output');
      if (parts.length) input.push({ role: 'assistant', content: parts });
      for (const c of Array.isArray(m.tool_calls) ? m.tool_calls : []) {
        const args = c.function?.arguments;
        input.push({ type: 'function_call', call_id: String(c.id ?? ''), name: String(c.function?.name ?? ''), arguments: typeof args === 'string' ? args : JSON.stringify(args ?? {}) });
      }
    } else if (m.role === 'tool') {
      const output = typeof m.content === 'string' ? m.content : responseParts(m.content, 'input');
      input.push({ type: 'function_call_output', call_id: String(m.tool_call_id ?? ''), output });
    } else {
      const parts = responseParts(m.content, 'input');
      if (parts.length) input.push({ role: ['system', 'developer'].includes(m.role) ? m.role : 'user', content: parts });
    }
  }
  const body = { model, input };
  if (Array.isArray(forward.tools) && forward.tools.length) {
    body.tools = forward.tools.map((t) => ({ type: 'function', name: t.function?.name, ...(t.function?.description ? { description: t.function.description } : {}), parameters: t.function?.parameters ?? { type: 'object', properties: {} }, strict: false }));
    const choice = forward.tool_choice;
    if (['auto', 'none', 'required'].includes(choice)) body.tool_choice = choice;
    else if (isObject(choice) && choice.function?.name) body.tool_choice = { type: 'function', name: choice.function.name };
    if (typeof forward.parallel_tool_calls === 'boolean') body.parallel_tool_calls = forward.parallel_tool_calls;
  }
  const rf = forward.response_format;
  if (isObject(rf) && rf.type === 'json_schema' && isObject(rf.json_schema)) body.text = { format: { type: 'json_schema', name: rf.json_schema.name ?? 'answer', schema: rf.json_schema.schema ?? {}, ...(typeof rf.json_schema.strict === 'boolean' ? { strict: rf.json_schema.strict } : {}) } };
  else if (isObject(rf) && rf.type === 'json_object') body.text = { format: { type: 'json_object' } };
  body.max_output_tokens = maxTokens;
  body.reasoning = { effort };
  body.store = false;
  if (cacheKey) body.prompt_cache_key = cacheKey;
  if (forward.stream) body.stream = true;
  // Left out: cache_control (OpenAI caches by itself), stop, and the sampling fields (refused by GPT-6 models).
  return body;
}

/** OpenAI's counts, with every uncached input token counted as a cache write when the write count is missing (never under). */
const responseCounts = (u = {}) => {
  const prompt = Number(u.input_tokens) || 0;
  const details = u.input_tokens_details ?? {};
  const cached = Math.min(prompt, Number(details.cached_tokens) || 0);
  const written = typeof details.cache_write_tokens === 'number' ? details.cache_write_tokens : prompt - cached;
  return { prompt, completion: Number(u.output_tokens) || 0, cached, written };
};
const responseFinish = (r, calls) => {
  if (r?.status === 'incomplete') return r.incomplete_details?.reason === 'content_filter' ? 'content_filter' : 'length';
  return calls ? 'tool_calls' : 'stop';
};

/** A Responses answer as an OpenAI chat completion. */
export function fromResponses(r, model) {
  let text = '';
  let refusal = '';
  const calls = [];
  for (const item of r.output ?? []) {
    if (item.type === 'message') {
      for (const p of item.content ?? []) {
        if (p.type === 'output_text') text += p.text ?? '';
        if (p.type === 'refusal') refusal += p.refusal ?? '';
      }
    } else if (item.type === 'function_call') calls.push({ id: item.call_id, type: 'function', function: { name: item.name, arguments: item.arguments ?? '' } });
  }
  const message = { role: 'assistant', content: text || null };
  if (calls.length) message.tool_calls = calls;
  if (refusal) message.refusal = refusal;
  return { id: r.id, object: 'chat.completion', created: Math.floor(Date.now() / 1000), model, choices: [{ index: 0, message, finish_reason: responseFinish(r, calls.length > 0) }], usage: chatUsage(responseCounts(r.usage)) };
}

/** Turns the Responses stream into the chat format, event by event. */
function responsesStream(model) {
  const read = eventReader();
  let out = chatChunks('resp', model);
  const tools = new Map(); // output index -> tool call index
  let done = false;
  return (text) => {
    let emit = '';
    for (const data of read(text)) {
      if (done) break;
      let e;
      try {
        e = JSON.parse(data);
      } catch {
        continue;
      }
      if (e.type === 'response.created') {
        out = chatChunks(e.response?.id ?? 'resp', model);
        emit += out.chunk({ role: 'assistant', content: '' });
      } else if (e.type === 'response.output_item.added' && e.item?.type === 'function_call') {
        const k = tools.size;
        tools.set(e.output_index, k);
        emit += out.chunk({ tool_calls: [{ index: k, id: e.item.call_id, type: 'function', function: { name: e.item.name, arguments: e.item.arguments ?? '' } }] });
      } else if (e.type === 'response.output_text.delta') {
        if (e.delta) emit += out.chunk({ content: e.delta });
      } else if (e.type === 'response.refusal.delta') {
        if (e.delta) emit += out.chunk({ refusal: e.delta });
      } else if (e.type === 'response.function_call_arguments.delta' && tools.has(e.output_index)) {
        emit += out.chunk({ tool_calls: [{ index: tools.get(e.output_index), function: { arguments: e.delta ?? '' } }] });
      } else if (e.type === 'response.completed' || e.type === 'response.incomplete') {
        emit += out.end(responseFinish(e.response, tools.size > 0), chatUsage(responseCounts(e.response?.usage)));
        done = true;
      } else if (e.type === 'response.failed' || e.type === 'error') {
        emit += out.error('The model service stopped this answer. Try again.');
        done = true;
      }
    }
    return emit;
  };
}

const openai = {
  request(forward, { model, maxTokens, tier, apiKey, baseUrl, accountId }) {
    // A key per account (a one-way hash, never the id itself), so its requests share a cache.
    const cacheKey = `flowship-${createHash('sha256').update(String(accountId ?? '')).digest('hex').slice(0, 24)}`;
    return { url: `${baseUrl}/responses`, headers: { authorization: `Bearer ${apiKey}`, 'content-type': 'application/json' }, body: toResponses(forward, { model, maxTokens, effort: OPENAI_EFFORT[tier] ?? 'low', cacheKey }) };
  },
  json: (text, model) => JSON.stringify(fromResponses(JSON.parse(text), model)),
  stream: responsesStream,
};

/** What each provider is sent, and how its answers come back. */
export const ADAPTERS = { openrouter, anthropic, openai };
