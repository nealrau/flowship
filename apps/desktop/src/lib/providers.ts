/*
 * Provider detection for Code mode. A pasted key is matched by prefix, most
 * specific first. Ambiguous keys (plain "sk-" with no further marker, or
 * prefix-less keys) are reported as such so the UI can ask which provider.
 * Sources and caveats: docs/research (Code mode providers).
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
}

export const PROVIDERS: Record<ProviderId, ProviderInfo> = {
  anthropic: { id: 'anthropic', name: 'Anthropic', api: 'anthropic', baseUrl: 'https://api.anthropic.com', validatePath: '/v1/models' },
  openai: { id: 'openai', name: 'OpenAI', api: 'openai-compatible', baseUrl: 'https://api.openai.com/v1', validatePath: '/models' },
  openrouter: { id: 'openrouter', name: 'OpenRouter', api: 'openai-compatible', baseUrl: 'https://openrouter.ai/api/v1', validatePath: '/models' },
  groq: { id: 'groq', name: 'Groq', api: 'openai-compatible', baseUrl: 'https://api.groq.com/openai/v1', validatePath: '/models' },
  xai: { id: 'xai', name: 'xAI', api: 'openai-compatible', baseUrl: 'https://api.x.ai/v1', validatePath: '/models' },
  google: { id: 'google', name: 'Google Gemini', api: 'openai-compatible', baseUrl: 'https://generativelanguage.googleapis.com/v1beta/openai', validatePath: '/models' },
  mistral: { id: 'mistral', name: 'Mistral', api: 'openai-compatible', baseUrl: 'https://api.mistral.ai/v1', validatePath: '/models' },
  deepseek: { id: 'deepseek', name: 'DeepSeek', api: 'openai-compatible', baseUrl: 'https://api.deepseek.com/v1', validatePath: '/models' },
  custom: { id: 'custom', name: 'Custom OpenAI-compatible', api: 'openai-compatible', baseUrl: '', validatePath: '/models' },
};

const RULES: { test: RegExp; provider: ProviderId }[] = [
  { test: /^sk-ant-/, provider: 'anthropic' },
  { test: /^sk-or-/, provider: 'openrouter' },
  { test: /^sk-(proj|svcacct|admin)-/, provider: 'openai' },
  { test: /^gsk_/, provider: 'groq' },
  { test: /^xai-/, provider: 'xai' },
  { test: /^AIza[0-9A-Za-z_-]{35}$/, provider: 'google' },
];

export interface Detection {
  provider: ProviderId;
  /** "certain" when a unique prefix matched; "guess" when the key shape fits several providers. */
  confidence: 'certain' | 'guess' | 'unknown';
  candidates: ProviderId[];
}

export function detectProvider(rawKey: string): Detection {
  const key = rawKey.trim();
  for (const rule of RULES) if (rule.test.test(key)) return { provider: rule.provider, confidence: 'certain', candidates: [rule.provider] };
  if (/^sk-[A-Za-z0-9]{32}$/.test(key)) return { provider: 'deepseek', confidence: 'guess', candidates: ['deepseek', 'openai'] };
  if (/^sk-/.test(key)) return { provider: 'openai', confidence: 'guess', candidates: ['openai', 'deepseek', 'custom'] };
  if (/^[A-Za-z0-9]{32}$/.test(key)) return { provider: 'mistral', confidence: 'guess', candidates: ['mistral', 'custom'] };
  return { provider: 'custom', confidence: 'unknown', candidates: ['custom'] };
}

/** "sk-ant-api03-abcd...wxyz" becomes "sk-ant-...wxyz". Never show more. */
export function maskKey(rawKey: string): string {
  const key = rawKey.trim();
  const prefix = /^(sk-ant-|sk-or-v1-|sk-or-|sk-proj-|sk-svcacct-|sk-|gsk_|xai-|AIza)/.exec(key)?.[1] ?? '';
  return `${prefix}...${key.slice(-4)}`;
}
