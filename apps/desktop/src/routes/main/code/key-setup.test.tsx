// Idea 6, check 6.3: the key form asks for the key only, and a saved key
// shows the model Flow chose, with its reason and a Change option.
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { ProviderKeyStatus } from '@/bridge/types';
import { FLOW } from '../agent/flow';
import { FREE_KEYS_GUIDE, KeyForm, SavedKey, choiceWords, keyFormFields, trainingNote } from './key-setup';

const noop = () => undefined;

describe('key-setup', () => {
  it('asks for the key only, for every kind of key', () => {
    for (const key of ['sk-ant-api03-abcdefghijklmnop', 'gsk_abcdefghijklmnop', 'AQ.Ab8RN6abcdefghijkl', 'sk-or-v1-abcdefghijklmnop', 'hf_abcdefghijklmnop']) {
      expect(keyFormFields(key)).toEqual(['key']);
    }
    // A key whose shape fits several providers asks which one; an unknown one asks its address. Never a model.
    expect(keyFormFields('sk-0123456789abcdef0123456789abcdef')).toEqual(['key', 'provider']);
    expect(keyFormFields('my-local-word')).toEqual(['key', 'provider', 'baseUrl']);
    expect(keyFormFields('')).toEqual(['key']);
  });

  it('renders no model field when a key is pasted', () => {
    const html = renderToStaticMarkup(<KeyForm onSaved={noop} initialKey="sk-ant-api03-abcdefghijklmnop" />);
    expect(html).toContain('API key');
    expect(html).not.toContain('Show models');
    expect(html).not.toMatch(/>Model</);
    expect(html).toContain(`${FLOW} chooses the model from Anthropic&#x27;s own list when you save`);
    const groq = renderToStaticMarkup(<KeyForm onSaved={noop} initialKey="gsk_abcdefghijklmnop" />);
    expect(groq).not.toContain('Show models');
  });

  it('shows the model Flow chose, why, and Change', () => {
    const status: ProviderKeyStatus = { provider: 'groq', hint: 'gsk_...mnop', baseUrl: 'https://api.groq.com/openai/v1', model: 'meta-llama/llama-4-maverick-17b-128e-instruct', verified: true };
    const reason = 'It uses tools and sees pictures (known for this model family).';
    const html = renderToStaticMarkup(
      <SavedKey status={status} choice={{ model: status.model ?? '', by: 'flow', reason }} inUse showUse={false} onRemoved={noop} onUse={noop} onModelChanged={noop} />,
    );
    expect(html).toContain('meta-llama/llama-4-maverick-17b-128e-instruct');
    expect(html).toContain(`Chosen by ${FLOW}`);
    expect(html).toContain(reason);
    expect(html).toContain('>Change<');
    expect(html).toContain('aria-label="Change the Groq model"');
  });

  it('warns about training for every free tier it can recognize, with a link the user can open', () => {
    const google: ProviderKeyStatus = { provider: 'google', hint: 'AQ.A...wxyz', baseUrl: 'https://generativelanguage.googleapis.com/v1beta/openai', model: 'gemini-3.8-flash', verified: true };
    // Google's free tier, whoever chose the model.
    const html = renderToStaticMarkup(
      <SavedKey status={google} choice={{ model: 'gemini-3.8-flash', by: 'user', reason: '' }} inUse showUse={false} onRemoved={noop} onUse={noop} onModelChanged={noop} />,
    );
    expect(html).toContain('On Google&#x27;s free tier, Google may use what you send');
    expect(html).toContain(`href="${FREE_KEYS_GUIDE}"`);
    expect(FREE_KEYS_GUIDE).toMatch(/^https:\/\//);
    expect(html).not.toContain('see docs/');
    // OpenRouter's free models, chosen by Flow or typed by the user; NVIDIA's trial keys.
    expect(trainingNote('openrouter', 'google/gemma-4-31b-it:free')).toContain('to train models');
    expect(trainingNote('openrouter', 'x/model', { model: 'x/model', by: 'flow', reason: '', free: true })).toContain('to train models');
    expect(trainingNote('nvidia', 'nvidia/nemotron-3.5-super-vl-120b-a12b')).toContain('NVIDIA');
    // Paid models and providers that do not train on what is sent: no warning.
    expect(trainingNote('openrouter', 'anthropic/claude-opus-5-5')).toBeNull();
    expect(trainingNote('groq', 'qwen/qwen3.8-27b')).toBeNull();
    expect(trainingNote('anthropic', 'claude-opus-5-5')).toBeNull();
    const groq = renderToStaticMarkup(
      <SavedKey
        status={{ provider: 'groq', hint: 'gsk_...mnop', model: 'qwen/qwen3.8-27b', verified: true }}
        choice={{ model: 'qwen/qwen3.8-27b', by: 'flow', reason: 'It uses tools.' }}
        inUse
        showUse={false}
        onRemoved={noop}
        onUse={noop}
        onModelChanged={noop}
      />,
    );
    expect(groq).not.toContain('What free tiers do with your data');
  });

  it('says plainly when the user chose, or when no model could be chosen', () => {
    const status: ProviderKeyStatus = { provider: 'openai', hint: 'sk-proj-...abcd', model: 'gpt-4.1', verified: true };
    expect(choiceWords(status, { model: 'gpt-4.1', by: 'user', reason: '' })).toEqual({ tag: 'Chosen by you', line: null });
    const none: ProviderKeyStatus = { provider: 'custom', hint: 'cfut_...abcd', baseUrl: 'https://api.cloudflare.com/client/v4/accounts/x/ai/v1', verified: false };
    const words = choiceWords(none, { model: '', by: 'flow', reason: 'This service has no model list Flow can read. Type the model name with Change.' });
    expect(words.tag).toBeNull();
    expect(words.line).toContain('Type the model name with Change');
  });
});
