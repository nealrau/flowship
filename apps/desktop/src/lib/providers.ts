/*
 * Provider detection for Code mode and Flow's screen work. A pasted key is
 * matched by prefix, most specific first. Ambiguous keys (plain "sk-" with no
 * further marker, or prefix-less keys) are reported as such so the UI can ask
 * which provider; any other key is accepted as a custom OpenAI-compatible
 * service with its own address. Mirrors crates/flowship-core/src/providers.rs.
 * Sources and caveats: docs/research (Code mode providers), docs/free-keys.md.
 */
import type { ProviderId } from '@/bridge/types';

export interface ProviderInfo {
  id: ProviderId;
  name: string;
  /** Native Anthropic Messages API, or an OpenAI-compatible Chat Completions endpoint. */
  api: 'anthropic' | 'openai-compatible';
  baseUrl: string;
  /** Endpoint used to validate a key cheaply (lists models, costs nothing). */
  validatePath: string;
  /** Where to make a key, for providers with a free tier (docs/free-keys.md). */
  freeKeyUrl?: string;
  /** A short word on the key for this provider, shown with the form. */
  keyNote?: string;
  /**
   * Models to pick first when the provider's own list has them: ones that
   * see pictures and use tools, for Flow's screen work. Never guessed into a
   * request: a model is picked only from the provider's current list.
   */
  preferredModels?: string[];
}

export const PROVIDERS: Record<ProviderId, ProviderInfo> = {
  anthropic: { id: 'anthropic', name: 'Anthropic', api: 'anthropic', baseUrl: 'https://api.anthropic.com', validatePath: '/v1/models' },
  openai: { id: 'openai', name: 'OpenAI', api: 'openai-compatible', baseUrl: 'https://api.openai.com/v1', validatePath: '/models', preferredModels: ['gpt-4.1', 'gpt-4o'] },
  openrouter: {
    id: 'openrouter',
    name: 'OpenRouter',
    api: 'openai-compatible',
    baseUrl: 'https://openrouter.ai/api/v1',
    validatePath: '/models',
    freeKeyUrl: 'https://openrouter.ai/keys',
    keyNote: 'Models ending in :free cost nothing: 50 requests a day, or 1,000 after a one-time $10 top-up.',
    preferredModels: ['nvidia/nemotron-3.5-super-vl:free', 'google/gemma-4-31b-it:free'],
  },
  groq: {
    id: 'groq',
    name: 'Groq',
    api: 'openai-compatible',
    baseUrl: 'https://api.groq.com/openai/v1',
    validatePath: '/models',
    freeKeyUrl: 'https://console.groq.com/keys',
    keyNote: 'Free tier, no card: about 1,000 requests a day. Groq does not keep your data by default.',
    preferredModels: ['qwen/qwen3.8-27b', 'meta-llama/llama-4-maverick-17b-128e-instruct'],
  },
  xai: { id: 'xai', name: 'xAI', api: 'openai-compatible', baseUrl: 'https://api.x.ai/v1', validatePath: '/models' },
  google: {
    id: 'google',
    name: 'Google Gemini',
    api: 'openai-compatible',
    baseUrl: 'https://generativelanguage.googleapis.com/v1beta/openai',
    validatePath: '/models',
    freeKeyUrl: 'https://aistudio.google.com/api-keys',
    keyNote: 'Free tier, no card. Google may use what you send to improve its products.',
    preferredModels: ['gemini-3.8-flash', 'gemini-4-hydrogen', 'gemini-flash-latest'],
  },
  mistral: {
    id: 'mistral',
    name: 'Mistral',
    api: 'openai-compatible',
    baseUrl: 'https://api.mistral.ai/v1',
    validatePath: '/models',
    preferredModels: ['mistral-medium-latest', 'mistral-small-latest', 'pixtral-large-latest'],
  },
  deepseek: { id: 'deepseek', name: 'DeepSeek', api: 'openai-compatible', baseUrl: 'https://api.deepseek.com/v1', validatePath: '/models' },
  cerebras: {
    id: 'cerebras',
    name: 'Cerebras',
    api: 'openai-compatible',
    baseUrl: 'https://api.cerebras.ai/v1',
    validatePath: '/models',
    preferredModels: ['qwen-3.8-27b', 'gpt-oss-120b'],
  },
  huggingface: { id: 'huggingface', name: 'Hugging Face', api: 'openai-compatible', baseUrl: 'https://router.huggingface.co/v1', validatePath: '/models' },
  nvidia: {
    id: 'nvidia',
    name: 'NVIDIA',
    api: 'openai-compatible',
    baseUrl: 'https://integrate.api.nvidia.com/v1',
    validatePath: '/models',
    freeKeyUrl: 'https://build.nvidia.com/settings/api-keys',
    keyNote: 'Free for trying things out in the NVIDIA Developer Program. NVIDIA may use what you send.',
    preferredModels: ['nvidia/nemotron-3.5-super-vl-120b-a12b'],
  },
  together: { id: 'together', name: 'Together AI', api: 'openai-compatible', baseUrl: 'https://api.together.xyz/v1', validatePath: '/models' },
  custom: { id: 'custom', name: 'Other OpenAI-compatible service', api: 'openai-compatible', baseUrl: '', validatePath: '/models' },
};

const RULES: { test: RegExp; provider: ProviderId }[] = [
  { test: /^sk-ant-/, provider: 'anthropic' },
  { test: /^sk-or-/, provider: 'openrouter' },
  { test: /^sk-(proj|svcacct|admin)-/, provider: 'openai' },
  { test: /^gsk_/, provider: 'groq' },
  { test: /^xai-/, provider: 'xai' },
  { test: /^AQ\./, provider: 'google' },
  { test: /^AIza[0-9A-Za-z_-]{35}$/, provider: 'google' },
  { test: /^csk-/, provider: 'cerebras' },
  { test: /^hf_/, provider: 'huggingface' },
  { test: /^nvapi-/, provider: 'nvidia' },
  { test: /^tgp_v1_/, provider: 'together' },
];

/** Every key prefix FlowShip knows, longest first, for the detection line and the masked hint. */
export const KEY_PREFIX = /^(sk-ant-|sk-or-v1-|sk-or-|sk-proj-|sk-svcacct-|sk-admin-|tgp_v1_|nvapi-|cfut_|cfat_|gsk_|xai-|csk-|hf_|AQ\.|AIza|sk-)/;

/** GitHub tokens: GitHub Models closed on July 30, 2026, so they cannot run models. */
export const GITHUB_TOKEN = /^(github_pat_|ghp_|gho_)/;

/** Cloudflare Workers AI: free each day, no card, keeps no prompts; the address holds the account id. */
export const CLOUDFLARE = {
  baseUrl: 'https://api.cloudflare.com/client/v4/accounts/ACCOUNT_ID/ai/v1',
  /** Cloudflare has no model list for this API, so these come from its docs (docs/free-keys.md). */
  models: ['@cf/google/gemma-4-26b-a4b-it', '@cf/qwen/qwen3.8-27b'],
};

export interface Detection {
  provider: ProviderId;
  /** "certain" when a unique prefix matched; "guess" when the key shape fits several providers. */
  confidence: 'certain' | 'guess' | 'unknown';
  candidates: ProviderId[];
  /** A service FlowShip knows that is saved as Other with its own address. */
  service?: 'cloudflare';
}

export function detectProvider(rawKey: string): Detection {
  const key = rawKey.trim();
  for (const rule of RULES) if (rule.test.test(key)) return { provider: rule.provider, confidence: 'certain', candidates: [rule.provider] };
  if (/^(cfut_|cfat_)/.test(key)) return { provider: 'custom', confidence: 'certain', candidates: ['custom'], service: 'cloudflare' };
  if (/^sk-[A-Za-z0-9]{32}$/.test(key)) return { provider: 'deepseek', confidence: 'guess', candidates: ['deepseek', 'openai'] };
  if (/^sk-/.test(key)) return { provider: 'openai', confidence: 'guess', candidates: ['openai', 'deepseek', 'custom'] };
  if (/^[A-Za-z0-9]{32}$/.test(key)) return { provider: 'mistral', confidence: 'guess', candidates: ['mistral', 'custom'] };
  return { provider: 'custom', confidence: 'unknown', candidates: ['custom'] };
}

/** "sk-ant-api03-abcd...wxyz" becomes "sk-ant-...wxyz". Never show more. */
export function maskKey(rawKey: string): string {
  const key = rawKey.trim();
  const prefix = KEY_PREFIX.exec(key)?.[1] ?? '';
  return `${prefix}...${key.slice(-4)}`;
}

/** The first preferred model the provider lists, or none: a pick, never a guess. */
export function preferredModel(provider: ProviderId, listed: string[]): string | undefined {
  return PROVIDERS[provider]?.preferredModels?.find((m) => listed.includes(m));
}

/** Providers with a free tier, for "No key yet?" links. */
export const FREE_KEY_PROVIDERS: ProviderId[] = (Object.keys(PROVIDERS) as ProviderId[]).filter((id) => PROVIDERS[id].freeKeyUrl);
