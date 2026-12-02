/*
 * The provider key for Code mode. Pasting detects the provider live, says
 * whether that is certain or a guess, and lets the user pick when the key's
 * shape fits several providers. Claude subscription tokens are refused with a
 * reason. Saving hands the key to the Keychain (bridge.code.saveKey); from
 * then on only the masked hint is shown, with Remove.
 */
import { useEffect, useId, useRef, useState } from 'react';
import { bridge } from '@/bridge';
import type { ProviderId, ProviderKeyStatus } from '@/bridge/types';
import { PROVIDERS, detectProvider, type Detection } from '@/lib/providers';
import { Button } from '@ui/components/button';
import { Dialog } from '@ui/components/dialog';
import { Field, Input, Select, type SelectOption } from '@ui/components/input';
import { SegmentedControl } from '@ui/components/segmented-control';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { APP } from '../agent/flow';
import { Panel, Tag, errorText } from '../agent/panel';

/** Claude.ai and Claude Code subscription tokens: not API keys, and not for other apps. */
const SUBSCRIPTION = /^sk-ant-oat/;
const KNOWN_PREFIX = /^(sk-ant-|sk-or-v1-|sk-or-|sk-proj-|sk-svcacct-|sk-admin-|gsk_|xai-|AIza|sk-)/;

/** Placeholder examples only: the field starts empty and nothing is filled in for you. */
const MODEL_EXAMPLE: Partial<Record<ProviderId, string>> = {
  openai: 'gpt-4.1',
  openrouter: 'openai/gpt-4.1',
  groq: 'llama-3.3-70b-versatile',
  xai: 'grok-4',
  google: 'gemini-2.5-pro',
  mistral: 'mistral-large-latest',
  deepseek: 'deepseek-chat',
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
  if (detection.confidence === 'certain')
    return (
      <p className="flex items-start gap-2 text-[13px] leading-5 text-ink">
        <PixelIcon name="check" className="mt-[2px] shrink-0" />
        <span>
          <strong className="font-semibold">{name}</strong>. Certain: only {name} keys start with <code className="font-pixel text-px-1">{prefix}</code>.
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
      <span>{APP} does not recognize this key&apos;s shape. Pick the provider it came from.</span>
    </p>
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
  const detection = trimmed && !subscription ? detectProvider(trimmed) : null;
  const prefix = KNOWN_PREFIX.exec(trimmed)?.[1] ?? '';
  // The user's pick counts only while it is one of the candidates for this key.
  const candidates: ProviderId[] = detection ? (detection.confidence === 'unknown' ? ALL_PROVIDERS.map((o) => o.value) : detection.candidates) : [];
  const provider: ProviderId | null = detection ? (picked && candidates.includes(picked) ? picked : detection.provider) : null;
  const custom = provider === 'custom';
  // The native side never guesses a model, so every provider but Anthropic needs one named.
  const needsModel = Boolean(provider) && provider !== 'anthropic';
  const baseUrlProblem = custom && baseUrl.trim() && !/^https?:\/\/\S+$/.test(baseUrl.trim()) ? 'Use a full address that starts with https://' : null;
  const ready = Boolean(provider) && !subscription && (!needsModel || model.trim()) && (!custom || (baseUrl.trim() && !baseUrlProblem));

  const save = async () => {
    if (!ready || !provider || !detection) return;
    setSaving(true);
    setError(null);
    try {
      const options: { baseUrl?: string; model?: string } = {};
      if (custom) options.baseUrl = baseUrl.trim();
      else if (detection.confidence !== 'certain') options.baseUrl = PROVIDERS[provider].baseUrl;
      if (needsModel && model.trim()) options.model = model.trim();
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
      className="flex flex-col gap-4"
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
            : (error ?? undefined)
        }
        hint={trimmed ? undefined : `Paste a key from ${(['anthropic', 'openai', 'openrouter', 'groq', 'xai', 'google', 'mistral', 'deepseek'] as ProviderId[]).map(providerName).join(', ')}, or any OpenAI-compatible service.`}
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

      {detection && <DetectionLine detection={detection} prefix={prefix} />}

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

      {(custom || needsModel) && provider && (
        <div className="grid gap-4 @xl:grid-cols-2">
          {custom && (
            <Field label="Base URL" hint="The OpenAI-compatible endpoint, ending in /v1 for most services." error={baseUrlProblem ?? undefined} required>
              <Input value={baseUrl} onChange={(event) => setBaseUrl(event.target.value)} placeholder="https://example.com/v1" spellCheck={false} autoCapitalize="off" autoCorrect="off" />
            </Field>
          )}
          {needsModel && (
            <Field label="Model" hint={`The model id exactly as ${providerName(provider)} lists it. ${APP} does not guess one.`} required>
              <Input
                value={model}
                onChange={(event) => setModel(event.target.value)}
                placeholder={MODEL_EXAMPLE[provider] ? `For example ${MODEL_EXAMPLE[provider]}` : 'model-name'}
                spellCheck={false}
                autoCapitalize="off"
                autoCorrect="off"
                className="font-pixel text-px-1"
              />
            </Field>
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
        <span className="text-[13px] leading-5 text-ink-muted">{APP} keeps the key in your Mac&apos;s Keychain and never shows it again.</span>
      </div>
    </form>
  );
}

export function SavedKey({ status, onRemoved }: { status: ProviderKeyStatus; onRemoved: (provider: ProviderId) => void }) {
  const [confirm, setConfirm] = useState(false);
  const [removing, setRemoving] = useState(false);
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
        <span className="flex-1" />
        <Button size="sm" variant="danger" icon={<PixelIcon name="trash" />} onClick={() => setConfirm(true)} aria-label={`Remove the ${name} key`}>
          Remove
        </Button>
      </div>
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

export function KeyPanel({
  keys,
  onChange,
  focusToken = 0,
}: {
  keys: ProviderKeyStatus[];
  onChange: (next: { saved?: ProviderKeyStatus; removed?: ProviderId }) => void;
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
    <Panel as="section" aria-labelledby={headingId} className="flex flex-col gap-4 p-5">
      <h2 id={headingId} ref={headingRef} tabIndex={-1} className="font-display text-disp-1 text-ink">
        {keys.length === 0 ? 'Paste your API key' : keys.length === 1 ? 'Your key' : 'Your keys'}
      </h2>
      {keys.length === 0 && (
        <p className="text-[14px] leading-6 text-ink-muted">
          Code mode works with a key from the model provider you choose. You pay that provider for what you use; {APP} adds nothing on top.
        </p>
      )}
      {keys.map((status) => (
        <SavedKey key={status.provider} status={status} onRemoved={(removed) => onChange({ removed })} />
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
          Use a different key
        </Button>
      )}
    </Panel>
  );
}
