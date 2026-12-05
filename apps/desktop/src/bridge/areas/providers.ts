/*
 * The bridge for provider behavior and automatic model selection (ideas 5 and 6). Owner: builder-models.
 * One file per area (docs/flow-upgrade/contracts.md): its settings (mirroring
 * src-tauri/src/settings/providers.rs, camelCase JSON, same defaults), the events
 * it sends to the webviews, its commands, and both implementations of them.
 *
 * Flow chooses the model when a key is saved (src-tauri keys.rs and
 * flowship_core::model_pick): from the provider's own list, preferring one
 * that uses tools and sees pictures, with a one-line reason. The user can
 * change it; a model the user chose stays when Flow looks at the list again.
 */
import { invoke } from '@tauri-apps/api/core';
import type { ProviderId, ProviderKeyStatus } from '../types';

// eslint-disable-next-line @typescript-eslint/no-empty-object-type
export interface ProviderSettings {}

export const providerDefaults: ProviderSettings = {};

/** The model a saved key uses, who chose it, and why. */
export interface ModelChoice {
  model: string;
  /** "flow" when Flow chose it from the provider's list, "user" when the user did. */
  by: 'flow' | 'user';
  /** One plain sentence: why Flow chose it, or what went wrong reading the list. */
  reason: string;
  /** A free variant: the key panel says what a free tier may do with what is sent. */
  free?: boolean;
  /** The fast model Flow uses for quick steps, when it chose a pair (Agent speed); the reason says so. */
  fast?: string;
}

/** Events this area sends to the webviews: name to payload. */
// eslint-disable-next-line @typescript-eslint/no-empty-object-type
export interface ProviderEvents {}

/** Commands of this area, as `bridge.providers`. */
export interface ProviderBridge {
  /** Who chose each saved key's model, by provider id. */
  choices(): Promise<Partial<Record<ProviderId, ModelChoice>>>;
  /** Flow chooses the model again from the provider's list (after the user had chosen one). */
  letFlowChoose(provider: ProviderId): Promise<{ status: ProviderKeyStatus; choice: ModelChoice }>;
  /**
   * Reads each saved key's model list again: Flow's own choices follow the
   * list, a model the user chose stays while the provider still lists it.
   */
  refresh(): Promise<Partial<Record<ProviderId, ModelChoice>>>;
}

/** Native: each method calls a Tauri command (snake_case) in src-tauri. */
export const call = <T>(cmd: string, args?: Record<string, unknown>) => invoke<T>(cmd, args);
export const providerTauri: ProviderBridge = {
  choices: () => call('providers_choices'),
  letFlowChoose: (provider) => call('providers_let_flow_choose', { provider }),
  refresh: () => call('providers_refresh'),
};

/** What the browser preview's providers list, and what Flow would choose from them. */
const SAMPLE: Partial<Record<ProviderId, ModelChoice>> = {
  anthropic: {
    model: 'claude-opus-5-5',
    by: 'flow',
    fast: 'claude-haiku-5-5',
    reason:
      "It uses tools (known for this model family) and sees pictures (Anthropic's list says so). For quick steps Flow uses claude-haiku-5-5, which answers faster; it switches to claude-opus-5-5 to plan a task and when a step goes wrong.",
  },
  openai: { model: 'gpt-6.2-sol', by: 'flow', reason: 'It uses tools and sees pictures (known for this model family).' },
  openrouter: { model: 'nvidia/nemotron-3.5-super-vl:free', by: 'flow', reason: "It uses tools and sees pictures (OpenRouter's list says so). It is free to use." },
  google: { model: 'gemini-flash-latest', by: 'flow', reason: 'It uses tools and sees pictures (known for this model family).' },
  groq: { model: 'meta-llama/llama-4-maverick-17b-128e-instruct', by: 'flow', reason: 'It uses tools and sees pictures (known for this model family).' },
};

/** Browser preview: answers from memory, so every screen works in a plain browser. */
export function providerMock(_emit: <K extends keyof ProviderEvents>(event: K, payload: ProviderEvents[K]) => void): ProviderBridge {
  const choices: Partial<Record<ProviderId, ModelChoice>> = { ...SAMPLE };
  return {
    async choices() {
      return { ...choices };
    },
    async letFlowChoose(provider) {
      const choice = SAMPLE[provider] ?? { model: '', by: 'flow' as const, reason: 'This service has no model list Flow can read. Type the model name with Change.' };
      choices[provider] = choice;
      return { status: { provider, hint: 'sk-...demo', model: choice.model || undefined, verified: true }, choice };
    },
    async refresh() {
      return { ...choices };
    },
  };
}
