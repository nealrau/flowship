/*
 * API keys for Code mode and Flow's screen work (D95). Any provider's key is
 * accepted: pasting detects the provider live, says whether that is certain
 * or a guess, and lets the user pick when the key's shape fits several
 * providers; an unknown key is saved for an OpenAI-compatible service at the
 * address the user gives. Claude subscription tokens are refused with a
 * reason. The form asks for the key only: when it is saved, Flow reads the
 * provider's own model list and chooses the model (idea 6), and the saved
 * key shows what Flow chose and why, with Change to pick another or let Flow
 * choose again. Saving hands the key to the Keychain (bridge.code.saveKey);
 * from then on only the masked hint is shown, with Use this key, Change, and
 * Remove. The newest key is the one in use.
 */
import { useEffect, useId, useRef, useState } from 'react';
import { bridge } from '@/bridge';
import type { ModelChoice } from '@/bridge/areas/providers';
import type { ProviderId, ProviderKeyStatus } from '@/bridge/types';
import { CLOUDFLARE, GITHUB_TOKEN, KEY_PREFIX, PROVIDERS, detectProvider, type Detection } from '@/lib/providers';
import { Button } from '@ui/components/button';
import { Dialog } from '@ui/components/dialog';
import { Field, Input, Select, type SelectOption } from '@ui/components/input';
import { SegmentedControl } from '@ui/components/segmented-control';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { APP, FLOW } from '../agent/flow';
import { WORDS } from '@/lib/system-words';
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
        OpenAI-compatible service works, including Ollama or LM Studio on this {WORDS.computer} (type any word as the key).
      </span>
    </p>
  );
}

/** "No key yet?": the providers with a free tier, and the guide. */
function FreeKeys() {
  return (
    <p className="text-[13px] leading-5 text-ink-muted">
      No key yet? Google Gemini, Groq, OpenRouter, and Cloudflare have free tiers, and Ollama runs models on your {WORDS.computer} for free.{' '}
      <a href={FREE_KEYS_GUIDE} target="_blank" rel="noreferrer" className="inline-flex items-center gap-1 text-ink underline underline-offset-2">
        How to get a free key
        <PixelIcon name="external" />
      </a>
    </p>
  );
}

/**
 * Change: the model, picked from the provider's own list (fetched with the
 * saved key) or typed. Flow chooses one by itself when the key is saved, so
 * this is only for a user who wants another.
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
  suggestions?: string[] | undefined;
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
      setNote(`${list.length} models from ${name}. Pick one, or type its name.`);
    } catch (e) {
      setNote(errorText(e));
    } finally {
      setLoading(false);
    }
  };

  const example = MODEL_EXAMPLE[provider];
  const hint = note ?? `The model id exactly as ${name} lists it. Show the models to pick one.`;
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

/** The fields the key form shows for a pasted key: never a model, since Flow chooses it (idea 6). */
export function keyFormFields(keyText: string, picked: ProviderId | null = null): ('key' | 'provider' | 'baseUrl')[] {
  const trimmed = keyText.trim();
  const detection = trimmed && !SUBSCRIPTION.test(trimmed) && !GITHUB_TOKEN.test(trimmed) ? detectProvider(trimmed) : null;
  if (!detection) return ['key'];
  const candidates = detection.confidence === 'unknown' ? ALL_PROVIDERS.map((o) => o.value) : detection.candidates;
  const provider = picked && candidates.includes(picked) ? picked : detection.provider;
  const fields: ('key' | 'provider' | 'baseUrl')[] = ['key'];
  if (detection.confidence !== 'certain') fields.push('provider');
  if (provider === 'custom') fields.push('baseUrl');
  return fields;
}

export function KeyForm({
  onSaved,
  onCancel,
  autoFocus = false,
  initialKey = '',
}: {
  onSaved: (status: ProviderKeyStatus) => void;
  onCancel?: (() => void) | undefined;
  autoFocus?: boolean;
  /** A key already pasted (tests and previews). */
  initialKey?: string;
}) {
  const [key, setKey] = useState(initialKey);
  const [show, setShow] = useState(false);
  const [picked, setPicked] = useState<ProviderId | null>(null);
  const [baseUrl, setBaseUrl] = useState('');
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
  const baseUrlProblem =
    custom && baseUrl.trim()
      ? !/^https?:\/\/\S+$/.test(baseUrl.trim())
        ? 'Use a full address that starts with https://'
        : baseUrl.includes('ACCOUNT_ID')
          ? 'Put your Cloudflare account ID in place of ACCOUNT_ID.'
          : null
      : null;
  const ready = Boolean(provider) && !subscription && (!custom || (baseUrl.trim() && !baseUrlProblem));
  const note = provider ? PROVIDERS[provider]?.keyNote : undefined;

  const save = async () => {
    if (!ready || !provider || !detection) return;
    setSaving(true);
    setError(null);
    try {
      // No model: Flow reads the provider's list and chooses one as the key is saved.
      const options: { baseUrl?: string; provider?: ProviderId } = {};
      if (custom) options.baseUrl = baseUrl.trim();
      if (detection.confidence !== 'certain') options.provider = provider;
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

      {provider && custom && (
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
      {provider && (
        <p className="flex items-start gap-2 text-[13px] leading-5 text-ink-muted">
          <PixelIcon name="info" className="mt-[2px] shrink-0" />
          <span>
            {FLOW} chooses the model from {providerName(provider)}&apos;s own list when you save: one that uses tools and sees pictures. You can change it after.
          </span>
        </p>
      )}

      <div className="flex flex-wrap items-center gap-3">
        <Button type="submit" variant="primary" icon={<PixelIcon name="lock" />} disabled={!ready} loading={saving}>
          {WORDS.saveKey}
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

/**
 * What a free tier may do with what Flow sends, for every free tier FlowShip
 * can recognize from the key: OpenRouter's free models, Google AI Studio keys
 * (free unless billing is on, which FlowShip cannot see), and NVIDIA's trial
 * keys. Null for the rest. The guide it links says more (docs/free-keys.md).
 */
export function trainingNote(provider: ProviderId, model: string | undefined, choice?: ModelChoice): string | null {
  if (provider === 'openrouter' && (model?.endsWith(':free') || (choice?.free && choice.model === model)))
    return `This is a free model. A free tier may use what you send, including what ${FLOW} reads on your screen, to train models.`;
  if (provider === 'google')
    return `On Google's free tier, Google may use what you send, including what ${FLOW} reads on your screen, to improve its products. Google says it does not do this for a key with billing turned on.`;
  if (provider === 'nvidia') return `NVIDIA's trial terms let NVIDIA use what you send, including what ${FLOW} reads on your screen.`;
  return null;
}

/** The training note for a saved key, with a link the user can open. */
function TrainingLine({ note }: { note: string }) {
  return (
    <p className="text-[13px] leading-5 text-ink-muted">
      {note}{' '}
      <a href={FREE_KEYS_GUIDE} target="_blank" rel="noreferrer" className="inline-flex items-center gap-1 text-ink underline underline-offset-2">
        What free tiers do with your data
        <PixelIcon name="external" />
      </a>
    </p>
  );
}

/** Who chose the model, in a word, and the line under it. */
export function choiceWords(status: ProviderKeyStatus, choice: ModelChoice | undefined): { tag: string | null; line: string | null } {
  const model = status.model ?? choice?.model;
  if (!model) return { tag: null, line: choice?.reason ?? `${FLOW} has not chosen a model yet. Use Change to let it choose, or pick one.` };
  if (choice?.by === 'user') return { tag: 'Chosen by you', line: null };
  if (choice?.by === 'flow') return { tag: `Chosen by ${FLOW}`, line: choice.reason };
  return { tag: null, line: null };
}

export function SavedKey({
  status,
  choice,
  inUse,
  showUse,
  onRemoved,
  onUse,
  onModelChanged,
}: {
  status: ProviderKeyStatus;
  /** Who chose the model and why, when known. */
  choice?: ModelChoice | undefined;
  /** Flow and Code use this key (the newest one). */
  inUse: boolean;
  /** More than one key is saved, so which one is in use matters. */
  showUse: boolean;
  onRemoved: (provider: ProviderId) => void;
  onUse: (keys: ProviderKeyStatus[]) => void;
  onModelChanged: (status: ProviderKeyStatus, choice?: ModelChoice) => void;
}) {
  const [confirm, setConfirm] = useState(false);
  const [removing, setRemoving] = useState(false);
  const [using, setUsing] = useState(false);
  const [editing, setEditing] = useState(!status.model && !choice?.model && Boolean(choice));
  const [model, setModel] = useState(status.model ?? '');
  const [savingModel, setSavingModel] = useState(false);
  const [choosing, setChoosing] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const titleId = useId();
  const provider = providerOf(status);
  const name = providerName(provider);
  const shownModel = status.model ?? choice?.model;
  const words = choiceWords(status, choice);
  const training = trainingNote(provider, shownModel, choice);

  const letFlowChoose = async () => {
    setChoosing(true);
    setError(null);
    try {
      const next = await bridge.providers.letFlowChoose(status.provider);
      setModel(next.status.model ?? '');
      setEditing(false);
      onModelChanged(next.status, next.choice);
    } catch (e) {
      setError(`${FLOW} could not choose a model. ${errorText(e)}`);
    } finally {
      setChoosing(false);
    }
  };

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
      onModelChanged(next, { model: model.trim(), by: 'user', reason: '' });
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
        {shownModel && <span className="font-pixel text-px-1 text-ink-muted">{shownModel}</span>}
        {words.tag && <Tag>{words.tag}</Tag>}
        {showUse && inUse && <Tag>In use</Tag>}
        <span className="flex-1" />
        {showUse && !inUse && (
          <Button size="sm" variant="secondary" icon={<PixelIcon name="check" />} loading={using} onClick={() => void use()}>
            Use this key
          </Button>
        )}
        <Button size="sm" variant="ghost" icon={<PixelIcon name="edit" />} aria-expanded={editing} aria-label={`Change the ${name} model`} onClick={() => setEditing((e) => !e)}>
          Change
        </Button>
        <Button size="sm" variant="danger" icon={<PixelIcon name="trash" />} onClick={() => setConfirm(true)} aria-label={`Remove the ${name} key`}>
          Remove
        </Button>
      </div>
      {words.line && <p className="text-[13px] leading-5 text-ink-muted">{words.line}</p>}
      {training && <TrainingLine note={training} />}
      {editing && (
        <form
          className="flex flex-col gap-3"
          onSubmit={(event) => {
            event.preventDefault();
            if (model.trim()) void saveModel();
          }}
        >
          <ModelPicker
            provider={status.provider}
            baseUrl={status.provider === 'custom' ? status.baseUrl : undefined}
            value={model}
            onChange={setModel}
            required
            suggestions={status.baseUrl?.includes('api.cloudflare.com') ? CLOUDFLARE.models : undefined}
          />
          <span className="flex flex-wrap gap-2">
            <Button type="submit" size="sm" variant="primary" disabled={!model.trim() || model.trim() === status.model} loading={savingModel}>
              Use this model
            </Button>
            {choice?.by !== 'flow' && (
              <Button size="sm" variant="secondary" loading={choosing} onClick={() => void letFlowChoose()}>
                Let {FLOW} choose
              </Button>
            )}
            <Button size="sm" variant="ghost" onClick={() => setEditing(false)}>
              Cancel
            </Button>
          </span>
        </form>
      )}
      <p className="text-[13px] leading-5 text-ink-muted">
        Stored in {WORDS.keyStore === 'Keychain' ? 'your Keychain' : WORDS.keyStore}; {APP} never shows it again.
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
            {APP} deletes it from {WORDS.keyStore === 'Keychain' ? 'your Keychain' : WORDS.keyStore}. Code mode stops working until you paste a key again.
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

/** The model lists are read again once per app session, when the key panel first shows. */
let refreshed = false;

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
  const [choices, setChoices] = useState<Partial<Record<ProviderId, ModelChoice>>>({});
  // Who chose each model; once a session, Flow reads the lists again so its choices follow them.
  const keyList = keys.map((k) => `${k.provider}:${k.model ?? ''}`).join(',');
  useEffect(() => {
    let live = true;
    const read = refreshed ? bridge.providers.choices() : bridge.providers.refresh();
    refreshed = true;
    read.then((next) => live && setChoices(next)).catch(() => undefined);
    return () => {
      live = false;
    };
  }, [keyList]);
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
          choice={choices[status.provider]}
          inUse={index === 0}
          showUse={keys.length > 1}
          onRemoved={(removed) => onChange({ removed })}
          onUse={(reordered) => onChange({ reordered })}
          onModelChanged={(changed, choice) => {
            if (choice) setChoices((c) => ({ ...c, [changed.provider]: choice }));
            onChange({ changed });
          }}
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
