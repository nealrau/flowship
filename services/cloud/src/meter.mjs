// Metering for Premium: what a request may cost at most (its reservation in
// the pace bucket) and what it really cost (from the usage the provider
// reports), from the dated price snapshot in services/cloud/pricing.
//
// Only counts are read: bytes, image count, token counts. The text of prompts
// and replies is never kept or logged.

import { readdirSync, readFileSync } from 'node:fs';
import { join, dirname, basename } from 'node:path';

const M = 1e6;

/**
 * The newest snapshot-YYYY-MM-DD.json in `dirOrFile`'s folder (a letter after the date marks a later
 * snapshot of the same day: snapshot-2026-12-04b.json), or the file itself.
 */
export function loadSnapshot(dirOrFile) {
  let file = dirOrFile;
  if (!/snapshot-\d{4}-\d{2}-\d{2}[a-z]?\.json$/.test(basename(dirOrFile))) {
    const dir = dirOrFile.endsWith('.json') ? dirname(dirOrFile) : dirOrFile;
    const files = readdirSync(dir)
      .filter((f) => /^snapshot-\d{4}-\d{2}-\d{2}[a-z]?\.json$/.test(f))
      .sort();
    if (!files.length) throw new Error(`No price snapshot in ${dir}. Run services/cloud/scripts/snapshot-prices.mjs.`);
    file = join(dir, files[files.length - 1]);
  }
  const snapshot = JSON.parse(readFileSync(file, 'utf8'));
  snapshot.file = file;
  return snapshot;
}

/** Prices (USD per token) for `model` at a prompt of `promptTokens`. */
export function pricesFor(snapshot, model, promptTokens = 0) {
  const base = snapshot.models[model];
  if (!base) throw new Error(`No price for ${model} in the snapshot of ${snapshot.fetchedAt}.`);
  let p = base;
  for (const o of base.longPrompt ?? []) if (promptTokens >= o.minPromptTokens) p = { ...base, ...o };
  const input = p.input / M;
  return {
    input,
    output: p.output / M,
    // A model without a cache price is charged the full input price for cached tokens.
    cacheRead: (p.cacheRead ?? p.input) / M,
    cacheWrite: (p.cacheWrite ?? p.input) / M,
    cacheWrite1h: (p.cacheWrite1h ?? p.cacheWrite ?? p.input) / M,
  };
}

/** True when the snapshot lists a cache price, so the provider caches prompts. */
export function cachesPrompts(snapshot, model) {
  const m = snapshot.models[model];
  return Boolean(m && m.cacheRead !== null && m.cacheRead !== undefined && m.cacheRead < m.input);
}

/** Thrown for a request Premium cannot meter. */
export class MeterError extends Error {
  constructor(message, status = 400) {
    super(message);
    this.status = status;
  }
}

const isObject = (v) => Boolean(v) && typeof v === 'object' && !Array.isArray(v);
const onlyKeys = (v, keys) => Object.keys(v).every((k) => keys.includes(k));
const FILE_TYPES = new Set(['file', 'input_audio', 'input_file', 'document', 'audio']);

/**
 * A recognised image part of a message's content array, in the exact shapes
 * the providers accept and nothing more: {type:"image_url", image_url:{url,
 * detail?}, cache_control?} or {type:"image", source:{type, media_type?,
 * data?, url?}, cache_control?}. Anything else is counted as text, in full.
 */
export function isImagePart(part) {
  if (!isObject(part)) return false;
  if (part.type === 'image_url') {
    return onlyKeys(part, ['type', 'image_url', 'cache_control']) && isObject(part.image_url) && onlyKeys(part.image_url, ['url', 'detail']) && typeof part.image_url.url === 'string' && /^(https:\/\/|data:image\/)/.test(part.image_url.url);
  }
  if (part.type === 'image') {
    return onlyKeys(part, ['type', 'source', 'cache_control']) && isObject(part.source) && onlyKeys(part.source, ['type', 'media_type', 'data', 'url']) && ['base64', 'url'].includes(part.source.type);
  }
  return false;
}

/**
 * Reads the size of what will be sent (the forwarded body without the model
 * and the output cap), without keeping its text. Only image parts inside a
 * message's `content` array count as images; every other byte counts.
 * Returns { textBytes, images, oneHourCache }.
 */
export function measure(body, { maxImages }) {
  if (!Array.isArray(body.messages) || body.messages.length === 0) throw new MeterError('The request has no messages.');
  let images = 0;
  const messages = body.messages.map((m) => {
    if (!isObject(m) || !Array.isArray(m.content)) return m;
    return {
      ...m,
      content: m.content.map((part) => {
        if (isObject(part) && FILE_TYPES.has(part.type)) throw new MeterError('Premium accepts text and images. Send files with your own key.');
        if (isImagePart(part)) {
          images += 1;
          return { type: 'image', cache_control: part.cache_control };
        }
        return part;
      }),
    };
  });
  if (images > maxImages) throw new MeterError(`Premium takes up to ${maxImages} images in one request.`, 413);
  const counted = JSON.stringify({ ...body, messages, model: undefined, max_tokens: undefined });
  const oneHourCache = /"ttl"\s*:\s*"1h"/.test(counted);
  return { textBytes: Buffer.byteLength(counted), images, oneHourCache };
}

/** The fixed allowance for the provider's own tool and format preamble, in tokens. */
export const PREAMBLE_TOKENS = 2000;

/**
 * What a request is expected to cost on `model`, reserved before it runs: the
 * input estimated from its size (`bytesPerToken` bytes of JSON per token, a
 * little more tokens than providers usually bill), every input token at the
 * highest input price (a cache write), and the expected output (at most the
 * output cap). The long-prompt price applies from the estimated token count.
 * A request that bills more than this is an overage (see overageCeiling).
 */
export function reservationFor(snapshot, model, size, { maxOutputTokens, imageTokenBound, bytesPerToken = 2.5, outputEstimate = 1024 }) {
  const inputTokens = Math.ceil(size.textBytes / bytesPerToken) + size.images * imageTokenBound + PREAMBLE_TOKENS;
  const p = pricesFor(snapshot, model, inputTokens);
  const inputPrice = Math.max(p.input, p.cacheWrite, size.oneHourCache ? p.cacheWrite1h : 0);
  const output = Math.min(maxOutputTokens, outputEstimate);
  return { usd: inputTokens * inputPrice + output * p.output, inputTokens, outputTokens: output };
}

/**
 * The most a request of this size can be billed at the snapshot's prices: at
 * most one token per byte (no tokenizer makes a token of less than one byte),
 * `imageTokenBound` per image, the preamble, all at the highest input price
 * and the long-prompt tier when it could apply, and the full output cap.
 */
export function maxCostFor(snapshot, model, size, { maxOutputTokens, imageTokenBound }) {
  const inputTokens = size.textBytes + size.images * imageTokenBound + PREAMBLE_TOKENS;
  const p = pricesFor(snapshot, model, inputTokens);
  const inputPrice = Math.max(p.input, p.cacheWrite, size.oneHourCache ? p.cacheWrite1h : 0);
  return inputTokens * inputPrice + maxOutputTokens * p.output;
}

/**
 * The largest reservation of any request the service accepts on `model`:
 * every text size up to `maxTextBytes` (each kilobyte and the limit itself),
 * 0 to `maxImages` images, with and without the 1-hour cache price. A wait
 * from an empty bucket is this divided by the refill rate, so this is the one
 * source of the published "first step" ceiling. Returns {usd, shape}.
 */
export function worstReservation(snapshot, model, limits) {
  let worst = { usd: 0, shape: null };
  const sizes = new Set([limits.maxTextBytes]);
  for (let b = 0; b <= limits.maxTextBytes; b += 1000) sizes.add(b);
  for (const textBytes of sizes) {
    for (let images = 0; images <= (limits.maxImages ?? 0); images++) {
      for (const oneHourCache of [false, true]) {
        const shape = { textBytes, images, oneHourCache };
        const r = reservationFor(snapshot, model, shape, limits);
        if (r.usd > worst.usd) worst = { usd: r.usd, inputTokens: r.inputTokens, shape };
      }
    }
  }
  return worst;
}

/**
 * The largest overage one request on `model` can have: the most it can be
 * billed minus its reservation, over every size up to `maxTextBytes` (checked
 * every kilobyte and at the long-prompt edges) with up to `maxImages` images.
 */
export function overageCeiling(snapshot, model, maxTextBytes, limits) {
  let worst = 0;
  const sizes = new Set([0, maxTextBytes]);
  for (let b = 0; b <= maxTextBytes; b += 1000) sizes.add(b);
  for (const o of snapshot.models[model]?.longPrompt ?? []) {
    const t = o.minPromptTokens;
    for (const b of [t - PREAMBLE_TOKENS, (t - PREAMBLE_TOKENS) * (limits.bytesPerToken ?? 2.5)]) if (b > 0 && b <= maxTextBytes) sizes.add(Math.floor(b));
  }
  for (const textBytes of sizes) {
    for (let images = 0; images <= (limits.maxImages ?? 0); images++) {
      for (const oneHourCache of [false, true]) {
        const size = { textBytes, images, oneHourCache };
        worst = Math.max(worst, maxCostFor(snapshot, model, size, limits) - reservationFor(snapshot, model, size, limits).usd);
      }
    }
  }
  return worst;
}

/** Token counts from an OpenAI-style usage object (with the cache fields providers add). */
export function readUsage(usage) {
  if (!usage || typeof usage !== 'object') return null;
  const prompt = Number(usage.prompt_tokens ?? usage.input_tokens ?? 0) || 0;
  const completion = Number(usage.completion_tokens ?? usage.output_tokens ?? 0) || 0;
  const details = usage.prompt_tokens_details ?? usage.input_tokens_details ?? {};
  const cached = Number(details.cached_tokens ?? usage.cache_read_input_tokens ?? 0) || 0;
  const written = Number(details.cache_write_tokens ?? usage.cache_creation_input_tokens ?? 0) || 0;
  const reported = typeof usage.cost === 'number' && Number.isFinite(usage.cost) ? usage.cost : null;
  return { prompt, completion, cached, written, reported };
}

/**
 * What a request really cost: cached input at the cache price, cache writes at
 * the write price, the rest of the input at the normal price, and the output.
 * When the provider reports its own cost and it is higher, that one counts.
 */
export function costOf(snapshot, model, counts, { oneHourCache = false } = {}) {
  const p = pricesFor(snapshot, model, counts.prompt);
  const cached = Math.min(counts.cached, counts.prompt);
  const written = Math.min(counts.written, counts.prompt - cached);
  const plain = Math.max(0, counts.prompt - cached - written);
  const computed = plain * p.input + cached * p.cacheRead + written * (oneHourCache ? p.cacheWrite1h : p.cacheWrite) + counts.completion * p.output;
  return counts.reported !== null && counts.reported > computed ? counts.reported : computed;
}
