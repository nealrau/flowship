/*
 * API keys for Code mode and Flow's screen work (D95). Any provider's key is
 * accepted: pasting detects the provider live, says whether that is certain
 * or a guess, and lets the user pick when the key's shape fits several
 * providers; an unknown key is saved for an OpenAI-compatible service at the
 * address the user gives. Claude subscription tokens are refused with a
 * reason. The model is picked from the provider's own list (Show models),
 * never guessed. Saving hands the key to the Keychain (bridge.code.saveKey);
 * from then on only the masked hint is shown, with Use this key, Change
 * model, and Remove. The newest key is the one in use.
 */
import { useEffect, useId, useRef, useState } from 'react';
import { bridge } from '@/bridge';
import type { ProviderId, ProviderKeyStatus } from '@/bridge/types';
import { CLOUDFLARE, GITHUB_TOKEN, KEY_PREFIX, PROVIDERS, detectProvider, preferredModel, type Detection } from '@/lib/providers';
import { Button } from '@ui/components/button';
import { Dialog } from '@ui/components/dialog';
import { Field, Input, Select, type SelectOption } from '@ui/components/input';
import { SegmentedControl } from '@ui/components/segmented-control';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { APP, FLOW } from '../agent/flow';
import { Panel, Tag, errorText } from '../agent/panel';

/** Claude.ai and Claude Code subscription tokens: not API keys, and not for other apps. */
const SUBSCRIPTION = /^sk-ant-oat/;
/** Where friends can get a free key, step by step. */
export const FREE_KEYS_GUIDE = 'https://github.com/nealrau/flowship/blob/master/docs/free-keys.md';

/** Placeholder examples only: the field starts empty and nothing is filled in for you. */
const MODEL_EXAMPLE: Partial<Record<ProviderId, string>> = {
  anthropic: 'claude-sonnet-5-5',
  openai: 'gpt-4.1',
  openrouter: 'google/gemma-4-31b-it:free',
  groq: 'qwen/qwen3.8-27b',
  xai: 'grok-4',
  google: 'gemini-3.8-flash',
  mistral: 'mistral-large-latest',
  deepseek: 'deepseek-chat',
  custom: 'qwen3:8b',
};

const ALL_PROVIDERS: SelectOption<ProviderId>[] = (Object.keys(PROVIDERS) as ProviderId[]).map((id) => ({ value: id, label: PROVIDERS[id].name }));

export function providerName(id: ProviderId): string {
  return PROVIDERS[id]?.name ?? id;
}

/** The provider a saved key belongs to. A chosen base URL names it when the key alone could not. */
export function providerOf(status: ProviderKeyStatus): ProviderId {
  if (status.baseUrl) {
    const match = (Object.values(PROVIDERS) as (typeof PROVIDERS)[ProviderId][]).find((p) => p.baseUrl && p.baseUrl === status.baseUrl);
    if (match) return match.id;
  }
  return status.provider;
}

function DetectionLine({ detection, prefix }: { detection: Detection; prefix: string }) {
  const name = providerName(detection.provider);
  if (detection.service === 'cloudflare')
    return (
      <p className="flex items-start gap-2 text-[13px] leading-5 text-ink">
        <PixelIcon name="check" className="mt-[2px] shrink-0" />
        <span>
          <strong className="font-semibold">Cloudflare Workers AI</strong>. Its address holds your account ID: find it in the Cloudflare dashboard, under Workers AI.
        </span>
      </p>
    );
  if (detection.confidence === 'certain')
    return (
      <p className="flex items-start gap-2 text-[13px] leading-5 text-ink">
        <PixelIcon name="check" className="mt-[2px] shrink-0" />
        <span>
          <strong className="font-semibold">{name}</strong>. Certain: only {name} keys start with <code className="font-pixel text-px-1">{prefix}</code>
          {prefix.endsWith('.') ? '' : '.'}
        </span>
      </p>
    );
  if (detection.confidence === 'guess') {
    const others = detection.candidates.filter((c) => c !== detection.provider).map(providerName);
    return (
      <p className="flex items-start gap-2 text-[13px] leading-5 text-ink">
        <PixelIcon name="help" className="mt-[2px] shrink-0" />
        <span>
          Probably <strong className="font-semibold">{name}</strong>, but that is a guess: {others.join(' and ')} {others.length === 1 ? 'uses' : 'use'} keys
          shaped like this too. Pick the one it came from.
        </span>
      </p>
    );
  }
  return (
    <p className="flex items-start gap-2 text-[13px] leading-5 text-ink">
      <PixelIcon name="help" className="mt-[2px] shrink-0" />
      <span>
        {APP} does not recognize this key&apos;s shape. That is fine: pick the provider it came from, or Other and its address. Any
        OpenAI-compatible service works, including Ollama or LM Studio on this Mac (type any word as the key).
      </span>
    </p>
  );
}

/** "No key yet?": the providers with a free tier, and the guide. */
function FreeKeys() {
  return (
    <p className="text-[13px] leading-5 text-ink-muted">
      No key yet? Google Gemini, Groq, OpenRouter, and Cloudflare have free tiers, and Ollama runs models on your Mac for free.{' '}
      <a href={FREE_KEYS_GUIDE} target="_blank" rel="noreferrer" className="inline-flex items-center gap-1 text-ink underline underline-offset-2">
        How to get a free key
        <PixelIcon name="external" />
      </a>
    </p>
  );
}

/**
 * The model, picked from the provider's own list (fetched with the key being
 * added, or the saved key) or typed. A preferred model the provider lists is
 * picked for an empty field: one that sees pictures and uses tools.
 */
function ModelPicker({
  provider,
  keyText,
  baseUrl,
  value,
  onChange,
  required,
  suggestions,
}: {
  provider: ProviderId;
  /** The key being added; empty to use the saved key. */
  keyText?: string;
  baseUrl?: string;
  value: string;
  onChange: (model: string) => void;
  required: boolean;
  /** Offered while the provider's own list is not loaded, for a service that has none. */
  suggestions?: string[];
}) {
  const listId = useId();
  const [models, setModels] = useState<string[] | null>(null);
  const [loading, setLoading] = useState(false);
  const [note, setNote] = useState<string | null>(null);
  const name = providerName(provider);
  // A list belongs to one provider and key.
  useEffect(() => {
    setModels(null);
    setNote(null);
  }, [provider, keyText, baseUrl]);

  const load = async () => {
    setLoading(true);
    setNote(null);
    try {
      const options: { key?: string; baseUrl?: string } = {};
      if (keyText) options.key = keyText;
      if (baseUrl) options.baseUrl = baseUrl;
      const list = await bridge.code.models(provider, options);
      setModels(list);
      const picked = value.trim() ? undefined : preferredModel(provider, list);
      if (picked) onChange(picked);
      setNote(
        picked
          ? `${list.length} models from ${name}. Picked ${picked}: it sees the screen and uses tools.`
          : `${list.length} models from ${name}. Pick one, or type its name.`,
      );
    } catch (e) {
      setNote(errorText(e));
    } finally {
      setLoading(false);
    }
  };

  const example = MODEL_EXAMPLE[provider] ?? PROVIDERS[provider]?.preferredModels?.[0];
  const hint =
    note ??
    (provider === 'anthropic'
      ? `Optional. Leave it empty for Anthropic's default, or show the models to pick a cheaper one.`
      : `The model id exactly as ${name} lists it. Show the models to pick one.`);
  return (
    <Field label="Model" hint={hint} required={required}>
      <div className="flex items-center gap-2">
        <Input
          value={value}
          onChange={(event) => onChange(event.target.value)}
          list={models || suggestions ? listId : undefined}
          placeholder={example ? `For example ${example}` : 'model-name'}
          spellCheck={false}
          autoCapitalize="off"
          autoCorrect="off"
          className="font-pixel text-px-1"
          wrapperClassName="min-w-0 flex-1"
        />
        <Button size="sm" variant="secondary" icon={<PixelIcon name="search" />} loading={loading} onClick={() => void load()} className="shrink-0">
          Show models
        </Button>
      </div>
      {(models ?? suggestions) && (
        <datalist id={listId}>
          {(models ?? suggestions ?? []).map((m) => (
            <option key={m} value={m} />
          ))}
        </datalist>
      )}
    </Field>
  );
}

export function KeyForm({ onSaved, onCancel, autoFocus = false }: { onSaved: (status: ProviderKeyStatus) => void; onCancel?: () => void; autoFocus?: boolean }) {
  const [key, setKey] = useState('');
  const [show, setShow] = useState(false);
  const [picked, setPicked] = useState<ProviderId | null>(null);
  const [baseUrl, setBaseUrl] = useState('');
  const [model, setModel] = useState('');
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const pickId = useId();
  const keyRef = useRef<HTMLInputElement | null>(null);
  // Focus on arrival only (after "Use a different key", or once the last key is removed).
  const focusOnMount = useRef(autoFocus);
  useEffect(() => {
    if (focusOnMount.current) keyRef.current?.focus();
  }, []);

  const trimmed = key.trim();
  const subscription = SUBSCRIPTION.test(trimmed);
  const github = GITHUB_TOKEN.test(trimmed);
  const detection = trimmed && !subscription && !github ? detectProvider(trimmed) : null;
  const cloudflare = detection?.service === 'cloudflare';
  const prefix = KEY_PREFIX.exec(trimmed)?.[1] ?? '';
  // The user's pick counts only while it is one of the candidates for this key.
  const candidates: ProviderId[] = detection ? (detection.confidence === 'unknown' ? ALL_PROVIDERS.map((o) => o.value) : detection.candidates) : [];
  const provider: ProviderId | null = detection ? (picked && candidates.includes(picked) ? picked : detection.provider) : null;
  const custom = provider === 'custom';
  // The native side never guesses a model, so every provider but Anthropic needs one named.
  const needsModel = Boolean(provider) && provider !== 'anthropic';
  const baseUrlProblem =
    custom && baseUrl.trim()
      ? !/^https?:\/\/\S+$/.test(baseUrl.trim())
        ? 'Use a full address that starts with https://'
        : baseUrl.includes('ACCOUNT_ID')
          ? 'Put your Cloudflare account ID in place of ACCOUNT_ID.'
          : null
      : null;
  const ready = Boolean(provider) && !subscription && (!needsModel || model.trim()) && (!custom || (baseUrl.trim() && !baseUrlProblem));
  const note = provider ? PROVIDERS[provider]?.keyNote : undefined;

  const save = async () => {
    if (!ready || !provider || !detection) return;
    setSaving(true);
    setError(null);
    try {
      const options: { baseUrl?: string; model?: string; provider?: ProviderId } = {};
      if (custom) options.baseUrl = baseUrl.trim();
      if (detection.confidence !== 'certain') options.provider = provider;
      if (model.trim()) options.model = model.trim();
      const status = await bridge.code.saveKey(trimmed, options);
      // The key leaves this screen's memory as soon as the Keychain has it.
      setKey('');
      setShow(false);
      onSaved(status);
    } catch (e) {
      setError(`The key was not saved. ${errorText(e)}`);
      keyRef.current?.focus();
    } finally {
      setSaving(false);
    }
  };

  return (
    <form
      className="flex flex-col gap-3"
      onSubmit={(event) => {
        event.preventDefault();
        void save();
      }}
    >
      <Field
        label="API key"
        error={
          subscription
            ? 'This is a Claude subscription token (it starts with sk-ant-oat), not an API key. Subscriptions for Claude.ai and Claude Code cannot be used by other apps. Create an API key in the Anthropic Console and paste that instead.'
            : github
              ? 'This is a GitHub token. GitHub Models closed on July 30, 2026, so GitHub tokens cannot run models anymore. A free key from Google AI Studio or Groq works instead.'
              : (error ?? undefined)
        }
        hint={trimmed ? undefined : 'A key from any AI provider: Anthropic, OpenAI, Google Gemini, Groq, OpenRouter, Mistral, and more, or any OpenAI-compatible service.'}
      >
        <Input
          ref={keyRef}
          type={show ? 'text' : 'password'}
          value={key}
          onChange={(event) => {
            setKey(event.target.value);
            setError(null);
          }}
          placeholder="sk-..."
          autoComplete="off"
          spellCheck={false}
          autoCapitalize="off"
          autoCorrect="off"
          wrapperClassName="h-10"
          className="font-pixel text-px-1"
          leading={<PixelIcon name="key" />}
          trailing={
            <Button size="icon-sm" variant="ghost" aria-label="Show the key" aria-pressed={show} onClick={() => setShow((s) => !s)}>
              <PixelIcon name={show ? 'eye-off' : 'eye'} />
            </Button>
          }
        />
      </Field>

      {!trimmed && <FreeKeys />}
      {detection && <DetectionLine detection={detection} prefix={prefix} />}
      {note && (
        <p className="flex items-start gap-2 text-[13px] leading-5 text-ink">
          <PixelIcon name="info" className="mt-[2px] shrink-0" />
          <span>{note}</span>
        </p>
      )}

      {detection && detection.confidence === 'guess' && (
        <div className="flex flex-col gap-2">
          <span id={pickId} className="font-pixel text-px-1 text-ink">
            Provider
          </span>
          <SegmentedControl<ProviderId>
            kind="radio"
            aria-labelledby={pickId}
            options={detection.candidates.map((c) => ({ value: c, label: providerName(c) }))}
            value={provider ?? undefined}
            onValueChange={setPicked}
            className="self-start"
          />
        </div>
      )}
      {detection && detection.confidence === 'unknown' && (
        <Field label="Provider">
          <Select<ProviderId> options={ALL_PROVIDERS} value={provider} onValueChange={setPicked} className="w-72" />
        </Field>
      )}

      {provider && (
        <div className="grid gap-4 @xl:grid-cols-2">
          {custom && (
            <Field
              label="Base URL"
              hint={cloudflare ? 'Your Cloudflare address, with your account ID in place of ACCOUNT_ID.' : 'The OpenAI-compatible endpoint, ending in /v1 for most services. Ollama: http://localhost:11434/v1'}
              error={baseUrlProblem ?? undefined}
              required
            >
              <Input
                value={baseUrl}
                onChange={(event) => setBaseUrl(event.target.value)}
                placeholder={cloudflare ? CLOUDFLARE.baseUrl : 'https://example.com/v1'}
                spellCheck={false}
                autoCapitalize="off"
                autoCorrect="off"
              />
            </Field>
          )}
          {(!custom || (baseUrl.trim() && !baseUrlProblem)) && (
            <div className={custom ? 'min-w-0' : 'min-w-0 @xl:col-span-2'}>
              <ModelPicker
                provider={provider}
                keyText={trimmed}
                baseUrl={custom ? baseUrl.trim() : undefined}
                value={model}
                onChange={setModel}
                required={needsModel}
                suggestions={cloudflare ? CLOUDFLARE.models : undefined}
              />
            </div>
          )}
        </div>
      )}

      <div className="flex flex-wrap items-center gap-3">
        <Button type="submit" variant="primary" icon={<PixelIcon name="lock" />} disabled={!ready} loading={saving}>
          Save to Keychain
        </Button>
        {onCancel && (
          <Button variant="ghost" onClick={onCancel}>
            Cancel
          </Button>
        )}
        <span className="text-[13px] leading-5 text-ink-muted">Never shown again once saved.</span>
      </div>
    </form>
  );
}

export function SavedKey({
  status,
  inUse,
  showUse,
  onRemoved,
  onUse,
  onModelChanged,
}: {
  status: ProviderKeyStatus;
  /** Flow and Code use this key (the newest one). */
  inUse: boolean;
  /** More than one key is saved, so which one is in use matters. */
  showUse: boolean;
  onRemoved: (provider: ProviderId) => void;
  onUse: (keys: ProviderKeyStatus[]) => void;
  onModelChanged: (status: ProviderKeyStatus) => void;
}) {
  const [confirm, setConfirm] = useState(false);
  const [removing, setRemoving] = useState(false);
  const [using, setUsing] = useState(false);
  const [editing, setEditing] = useState(false);
  const [model, setModel] = useState(status.model ?? '');
  const [savingModel, setSavingModel] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const titleId = useId();
  const provider = providerOf(status);
  const name = providerName(provider);

  const remove = async () => {
    setRemoving(true);
    setError(null);
    try {
      await bridge.code.removeKey(status.provider);
      setConfirm(false);
      onRemoved(status.provider);
    } catch (e) {
      setError(`The key was not removed. ${errorText(e)}`);
    } finally {
      setRemoving(false);
    }
  };

  const use = async () => {
    setUsing(true);
    setError(null);
    try {
      onUse(await bridge.code.useKey(status.provider));
    } catch (e) {
      setError(`${APP} still uses the other key. ${errorText(e)}`);
    } finally {
      setUsing(false);
    }
  };

  const saveModel = async () => {
    setSavingModel(true);
    setError(null);
    try {
      const next = await bridge.code.setModel(status.provider, model.trim());
      setEditing(false);
      onModelChanged(next);
    } catch (e) {
      setError(`The model did not change. ${errorText(e)}`);
    } finally {
      setSavingModel(false);
    }
  };

  return (
    <div className="flex flex-col gap-2">
      <div className="flex flex-wrap items-center gap-3">
        <PixelIcon name="key" className="shrink-0 text-ink" />
        <span className="font-pixel text-px-1 text-ink">{name}</span>
        <Tag>
          <span className="sr-only">Masked key: </span>
          {status.hint}
        </Tag>
        {status.model && <span className="font-pixel text-px-1 text-ink-muted">{status.model}</span>}
        {showUse && inUse && <Tag>In use</Tag>}
        <span className="flex-1" />
        {showUse && !inUse && (
          <Button size="sm" variant="secondary" icon={<PixelIcon name="check" />} loading={using} onClick={() => void use()}>
            Use this key
          </Button>
        )}
        <Button size="sm" variant="ghost" icon={<PixelIcon name="edit" />} aria-expanded={editing} onClick={() => setEditing((e) => !e)}>
          Change model
        </Button>
        <Button size="sm" variant="danger" icon={<PixelIcon name="trash" />} onClick={() => setConfirm(true)} aria-label={`Remove the ${name} key`}>
          Remove
        </Button>
      </div>
      {editing && (
        <form
          className="flex flex-col gap-3"
          onSubmit={(event) => {
            event.preventDefault();
            if (model.trim()) void saveModel();
          }}
        >
          <ModelPicker provider={status.provider} baseUrl={status.provider === 'custom' ? status.baseUrl : undefined} value={model} onChange={setModel} required />
          <span className="flex gap-2">
            <Button type="submit" size="sm" variant="primary" disabled={!model.trim() || model.trim() === status.model} loading={savingModel}>
              Save model
            </Button>
            <Button size="sm" variant="ghost" onClick={() => setEditing(false)}>
              Cancel
            </Button>
          </span>
        </form>
      )}
      <p className="text-[13px] leading-5 text-ink-muted">
        Stored in your Keychain; {APP} never shows it again.
        {status.verified ? ` ${name} accepted it.` : ` ${APP} has not checked it with ${name} yet.`}
      </p>
      {error && (
        <p role="alert" className="flex items-start gap-2 text-[13px] leading-5 text-ink">
          <PixelIcon name="warning" className="mt-[2px] shrink-0" />
          <span className="bg-mark px-1 text-on-mark">{error}</span>
        </p>
      )}
      <Dialog open={confirm} onOpenChange={setConfirm} role="alertdialog" aria-labelledby={titleId}>
        <div className="flex flex-col gap-3 p-5">
          <h3 id={titleId} className="font-display text-disp-1 text-ink">
            Remove the {name} key?
          </h3>
          <p className="text-[14px] leading-5 text-ink-muted">
            {APP} deletes it from your Keychain. Code mode stops working until you paste a key again.
          </p>
          <span className="flex justify-end gap-2 pt-1">
            <Button variant="ghost" onClick={() => setConfirm(false)}>
              Keep it
            </Button>
            <Button variant="danger" loading={removing} onClick={() => void remove()}>
              Remove key
            </Button>
          </span>
        </div>
      </Dialog>
    </div>
  );
}

export interface KeysChange {
  saved?: ProviderKeyStatus;
  removed?: ProviderId;
  /** The whole list in its new order, after "Use this key". */
  reordered?: ProviderKeyStatus[];
  /** A saved key with its new model. */
  changed?: ProviderKeyStatus;
}

export function KeyPanel({
  keys,
  onChange,
  focusToken = 0,
}: {
  keys: ProviderKeyStatus[];
  onChange: (next: KeysChange) => void;
  /** Bumped after a removal, so focus lands here instead of on the page. */
  focusToken?: number;
}) {
  const [adding, setAdding] = useState(false);
  const headingId = useId();
  const headingRef = useRef<HTMLHeadingElement | null>(null);
  const addRef = useRef<HTMLButtonElement | null>(null);
  const backToAdd = useRef(false);
  const showForm = keys.length === 0 || adding;
  const hasKeys = keys.length > 0;
  useEffect(() => {
    if (focusToken && hasKeys) headingRef.current?.focus();
  }, [focusToken, hasKeys]);
  useEffect(() => {
    if (adding || !backToAdd.current) return;
    backToAdd.current = false;
    addRef.current?.focus();
  }, [adding]);
  return (
    <Panel as="section" aria-labelledby={headingId} className="flex flex-col gap-3 p-4">
      <h2 id={headingId} ref={headingRef} tabIndex={-1} className="font-display text-disp-1 text-ink">
        {keys.length === 0 ? 'Paste your API key' : keys.length === 1 ? 'Your key' : 'Your keys'}
      </h2>
      {keys.length === 0 && <p className="text-[13px] leading-5 text-ink-muted">You pay the provider for what you use, or nothing on a free tier. {APP} adds nothing on top.</p>}
      {keys.length > 1 && <p className="text-[13px] leading-5 text-ink-muted">{FLOW} and Code use the key marked In use.</p>}
      {keys.map((status, index) => (
        <SavedKey
          key={status.provider}
          status={status}
          inUse={index === 0}
          showUse={keys.length > 1}
          onRemoved={(removed) => onChange({ removed })}
          onUse={(reordered) => onChange({ reordered })}
          onModelChanged={(changed) => onChange({ changed })}
        />
      ))}
      {showForm ? (
        <KeyForm
          autoFocus={adding || (focusToken > 0 && !hasKeys)}
          onSaved={(saved) => {
            setAdding(false);
            onChange({ saved });
          }}
          onCancel={
            keys.length > 0
              ? () => {
                  backToAdd.current = true;
                  setAdding(false);
                }
              : undefined
          }
        />
      ) : (
        <Button ref={addRef} variant="ghost" size="sm" icon={<PixelIcon name="plus" />} className="self-start" onClick={() => setAdding(true)}>
          Add another key
        </Button>
      )}
    </Panel>
  );
}
