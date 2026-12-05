#!/usr/bin/env node
// Part of scripts/measure-light-profile.sh (check 10.3). Runs the language model worker twice with the
// light profile's settings, once with the kept context and once without it (FLOWSHIP_LLM_NO_CACHE), sends
// the same requests to both, and prints one JSON line:
//   { cache, requestTokens, loadMs, primeMs, footprintMb: {loaded, peak, atRest}, rssMb, polishMs: [...],
//     contexts: [sizes the worker used, from its debug output], identical: bool, mismatches: [index], requests: n }
// The requests are made-up sentences (nothing real is sent anywhere). Short ones stay in the first 1,536
// tokens of the kept context; one of about 2,200 characters makes it grow to 3,072; one of about 4,000
// characters needs a context of its own, which the light profile makes by letting go of the kept one first;
// one of about 20,000 characters is over the request limit, so it runs alone in a context of up to 16,384
// tokens with the kept context let go, and the kept context is taken back after its answer (nothing is refused).
//   node scripts/measure-light-worker.mjs <flowship-llm binary> <model.gguf> [start,largest] [request tokens]
import { spawn, spawnSync } from 'node:child_process';
import { createInterface } from 'node:readline';

const [binary, model, cache = '1536,3072', requestTokens = '4096'] = process.argv.slice(2);
if (!binary || !model) {
  console.error('usage: measure-light-worker.mjs <flowship-llm> <model.gguf> [start,largest] [request tokens]');
  process.exit(2);
}

const SENTENCES = [
  'hey ashley um our board meeting is actually thursday actually scrap that it is this tuesday',
  'can you send the draft to marcus tonight and copy the whole team on it',
  'so basically i think we should move the launch to the fifteenth and tell the customers early',
  'remind me to uh call the dentist tomorrow morning before the stand up',
  'please add a line about the budget being on track and ask if there are any blockers',
  'i mean the quarterly numbers look fine but we should double check the churn figure first',
];

/** About `chars` characters of made-up dictation. */
function dictation(chars) {
  let text = '';
  for (let i = 0; text.length < chars; i++) text += `${SENTENCES[i % SENTENCES.length]} `;
  return text.trim();
}

const REQUESTS = [...SENTENCES, dictation(2200), ...SENTENCES, dictation(4000), dictation(20000), ...SENTENCES, dictation(2200)];

/** Runs every request on a fresh worker. `withCache` false sets FLOWSHIP_LLM_NO_CACHE. */
async function run(withCache) {
  const env = { ...process.env, FLOWSHIP_LLM_DEBUG: '1', FLOWSHIP_LLM_CACHE_TOKENS: cache, FLOWSHIP_LLM_REQUEST_TOKENS: requestTokens, FLOWSHIP_LLM_RELEASE_KEPT: '1' };
  if (!withCache) env.FLOWSHIP_LLM_NO_CACHE = '1';
  else delete env.FLOWSHIP_LLM_NO_CACHE;
  const child = spawn(binary, [], { env, stdio: ['pipe', 'pipe', 'pipe'] });
  let debug = '';
  child.stderr.on('data', (chunk) => (debug += chunk));
  const waiting = new Map();
  createInterface({ input: child.stdout }).on('line', (line) => {
    try {
      const message = JSON.parse(line);
      waiting.get(message.id)?.(message);
    } catch {
      // Not a protocol line.
    }
  });
  let next = 1;
  const call = (method, params = {}) =>
    new Promise((resolve, reject) => {
      const id = next++;
      const timer = setTimeout(() => reject(new Error(`${method} did not answer in 180 s`)), 180_000);
      waiting.set(id, (message) => {
        clearTimeout(timer);
        message.error ? reject(new Error(`${message.error.code}: ${message.error.message}`)) : resolve(message.result);
      });
      child.stdin.write(`${JSON.stringify({ id, method, params })}\n`);
    });
  const footprintMb = () => {
    const out = spawnSync('/usr/bin/footprint', ['-p', String(child.pid)], { encoding: 'utf8' });
    const match = /Footprint:\s*([\d.]+)\s*(KB|MB|GB)/i.exec(out.stdout ?? '');
    if (!match) return null;
    const n = Number(match[1]);
    const unit = match[2].toUpperCase();
    return Math.round(unit === 'GB' ? n * 1024 : unit === 'KB' ? n / 1024 : n);
  };
  const rssMb = () => {
    const kb = Number(spawnSync('/bin/ps', ['-o', 'rss=', '-p', String(child.pid)], { encoding: 'utf8' }).stdout.trim());
    return Number.isFinite(kb) ? Math.round(kb / 1024) : null;
  };
  try {
    const loaded = await call('load', { path: model });
    const atLoad = footprintMb();
    let peak = atLoad ?? 0;
    let afterShort = null;
    const sampler = setInterval(() => (peak = Math.max(peak, footprintMb() ?? 0)), 400);
    const outputs = [];
    const polishMs = [];
    for (const [i, text] of REQUESTS.entries()) {
      const started = Date.now();
      const result = await call('llm.polish', { text, names: [], tone: 'casual' });
      polishMs.push(Date.now() - started);
      outputs.push(result.text);
      peak = Math.max(peak, footprintMb() ?? 0);
      if (i === SENTENCES.length - 1) afterShort = footprintMb();
    }
    clearInterval(sampler);
    const atRest = footprintMb();
    await call('shutdown').catch(() => undefined);
    const contexts = [...new Set([...debug.matchAll(/context (\d+)/g)].map((m) => Number(m[1])))].sort((a, b) => a - b);
    return { loaded, atLoad, afterShort, peak, atRest, rss: rssMb(), polishMs, outputs, contexts };
  } finally {
    child.kill();
  }
}

try {
  const withCache = await run(true);
  const without = await run(false);
  const mismatches = withCache.outputs.map((o, i) => (o === without.outputs[i] ? -1 : i)).filter((i) => i >= 0);
  console.log(
    JSON.stringify({
      cache,
      requestTokens: Number(requestTokens),
      loadMs: withCache.loaded.loadMs,
      primeMs: withCache.loaded.primeMs,
      footprintMb: { loaded: withCache.atLoad, afterShort: withCache.afterShort, peak: withCache.peak, atRest: withCache.atRest },
      rssMb: withCache.rss,
      contexts: withCache.contexts,
      polishMs: withCache.polishMs,
      identical: mismatches.length === 0,
      mismatches,
      requests: REQUESTS.length,
    }),
  );
  process.exit(mismatches.length === 0 ? 0 : 1);
} catch (error) {
  console.error(String(error instanceof Error ? error.message : error));
  process.exit(1);
}
