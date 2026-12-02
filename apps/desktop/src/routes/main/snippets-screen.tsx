/*
 * Snippets: say a short phrase, get the full text. Add, edit and remove
 * triggers and their expansions, with the matching rules in plain words.
 */
import { useEffect, useId, useMemo, useRef, useState, type FormEvent } from 'react';
import { Button } from '@ui/components/button';
import { Field, Input, Textarea } from '@ui/components/input';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { bridge } from '@/bridge';
import type { Snippet } from '@/bridge/types';
import { useSnippets } from '@/lib/use-bridge';
import { useMain } from './context';
import { plural } from './format';
import { Panel, Rule, Screen, ScreenHeader, Section, useFocusAfterRender } from './kit';

const normalize = (trigger: string) => trigger.trim().replace(/\s+/g, ' ');

interface FormProps {
  initial?: Snippet;
  existing: readonly Snippet[];
  onSave: (snippet: { id?: string; trigger: string; expansion: string }) => Promise<void>;
  onCancel: () => void;
}

function SnippetForm({ initial, existing, onSave, onCancel }: FormProps) {
  const [trigger, setTrigger] = useState(initial?.trigger ?? '');
  const [expansion, setExpansion] = useState(initial?.expansion ?? '');
  const [errors, setErrors] = useState<{ trigger?: string; expansion?: string }>({});
  const [busy, setBusy] = useState(false);
  const triggerRef = useRef<HTMLInputElement | null>(null);
  const expansionRef = useRef<HTMLTextAreaElement | null>(null);
  const titleId = useId();

  useEffect(() => {
    triggerRef.current?.focus();
  }, []);

  const save = async (event: FormEvent) => {
    event.preventDefault();
    const t = normalize(trigger);
    const next: typeof errors = {};
    if (!t) next.trigger = 'Type the phrase you will say.';
    else {
      const clash = existing.find((s) => s.id !== initial?.id && normalize(s.trigger).toLowerCase() === t.toLowerCase());
      if (clash) next.trigger = `You already have a snippet for “${clash.trigger}”.`;
    }
    if (!expansion.trim()) next.expansion = 'Type the text FlowShip should put in.';
    setErrors(next);
    if (next.trigger) return triggerRef.current?.focus();
    if (next.expansion) return expansionRef.current?.focus();
    setBusy(true);
    try {
      await onSave({ id: initial?.id, trigger: t, expansion });
    } finally {
      setBusy(false);
    }
  };

  return (
    <Panel className="p-4">
      <form
        onSubmit={save}
        noValidate
        aria-labelledby={titleId}
        className="flex flex-col gap-4"
        onKeyDown={(event) => {
          if (event.key === 'Escape' && !event.defaultPrevented) {
            event.preventDefault();
            onCancel();
          }
        }}
      >
        <h3 id={titleId} className="font-pixel text-px-1 text-ink">
          {initial ? `Edit “${initial.trigger}”` : 'New snippet'}
        </h3>
        <Field label="When you say" error={errors.trigger} hint="A short phrase you would not say by accident, like “my address”.">
          <Input
            ref={triggerRef}
            value={trigger}
            autoComplete="off"
            placeholder="my address"
            onChange={(event) => {
              setTrigger(event.target.value);
              if (errors.trigger) setErrors((e) => ({ ...e, trigger: undefined }));
            }}
          />
        </Field>
        <Field label="FlowShip types" error={errors.expansion} hint="Typed exactly as written here, line breaks included.">
          <Textarea
            ref={expansionRef}
            value={expansion}
            autoGrow
            rows={3}
            maxRows={12}
            placeholder={'12 Harbor Street\nPortland, ME 04101'}
            onChange={(event) => {
              setExpansion(event.target.value);
              if (errors.expansion) setErrors((e) => ({ ...e, expansion: undefined }));
            }}
          />
        </Field>
        <div className="flex flex-wrap gap-2">
          <Button type="submit" variant="primary" loading={busy}>
            {initial ? 'Save changes' : 'Add snippet'}
          </Button>
          <Button onClick={onCancel}>Cancel</Button>
        </div>
      </form>
    </Panel>
  );
}

const RULES = [
  { title: 'Whole words only.', text: '“sign off” will not fire inside “design officer”.' },
  { title: 'Capitals do not matter.', text: '“Sign Off” and “sign off” are the same trigger.' },
  { title: 'The longest trigger wins.', text: 'If you have “calendar link” and “my calendar link”, saying the second one uses the second snippet.' },
  { title: 'Typed as written.', text: 'The text goes in exactly as you saved it, with its line breaks and capitals.' },
];

export function SnippetsScreen() {
  const { notify, dismissNotice, takeRequest, requestToken } = useMain();
  const { snippets, refresh } = useSnippets();
  const [editing, setEditing] = useState<string | null>(null);
  const [said, setSaid] = useState('');
  const newButton = useRef<HTMLButtonElement | null>(null);
  const focusLater = useFocusAfterRender();

  // "Add a snippet" from the command menu.
  useEffect(() => {
    if (takeRequest('snippets')?.action === 'add-snippet') setEditing('new');
  }, [requestToken, takeRequest]);

  const sorted = useMemo(() => [...snippets].sort((a, b) => a.trigger.localeCompare(b.trigger)), [snippets]);

  const finish = (focusId?: string) => {
    setEditing(null);
    focusLater(() => (focusId ? document.getElementById(`snippet-edit-${focusId}`) : newButton.current));
  };

  const save = async (snippet: { id?: string; trigger: string; expansion: string }) => {
    const saved = await bridge.snippets.upsert(snippet);
    refresh();
    setSaid(snippet.id ? `Saved “${saved.trigger}”.` : `Added “${saved.trigger}”.`);
    finish(saved.id);
  };

  const remove = async (snippet: Snippet) => {
    await bridge.snippets.remove(snippet.id);
    refresh();
    const id = `snippet-${snippet.id}`;
    notify({
      id,
      kind: 'info',
      title: `Removed “${snippet.trigger}”`,
      action: {
        label: 'Undo',
        onAction: () => {
          dismissNotice(id);
          void bridge.snippets.upsert({ trigger: snippet.trigger, expansion: snippet.expansion }).then(refresh);
        },
      },
    });
    focusLater(() => newButton.current);
  };

  return (
    <Screen>
      <ScreenHeader
        title="Snippets"
        actions={
          <Button ref={newButton} variant="primary" size="sm" icon={<PixelIcon name="plus" />} disabled={editing === 'new'} onClick={() => setEditing('new')}>
            New snippet
          </Button>
        }
      >
        <p>Say a short phrase and FlowShip types the full text. Handy for links, addresses, and sign-offs.</p>
      </ScreenHeader>

      <div className="flex flex-col gap-12">
        {editing === 'new' && <SnippetForm existing={snippets} onSave={save} onCancel={() => finish()} />}

        <Section
          title="Your snippets"
          description={snippets.length ? `${plural(snippets.length, 'snippet')}, in order of what you say.` : undefined}
          actions={
            <span role="status" className="text-[13px] leading-5 text-ink-muted">
              {said}
            </span>
          }
        >
          {sorted.length === 0 ? (
            <p className="text-[14px] leading-6 text-ink-muted">No snippets yet. Try one for your email address or a meeting link.</p>
          ) : (
            <ul className="flex flex-col">
              {sorted.map((snippet, i) => (
                <li key={snippet.id}>
                  {i > 0 && <Rule />}
                  {editing === snippet.id ? (
                    <div className="py-4">
                      <SnippetForm initial={snippet} existing={snippets} onSave={save} onCancel={() => finish(snippet.id)} />
                    </div>
                  ) : (
                    <div className="flex flex-col gap-2 py-4">
                      <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
                        <p className="flex min-w-0 items-center gap-2 text-[15px] leading-6 text-ink">
                          <PixelIcon name="mic" className="shrink-0 text-ink-muted" />
                          <span className="sr-only">When you say </span>
                          <span className="truncate font-medium">“{snippet.trigger}”</span>
                        </p>
                        <span className="flex shrink-0 gap-1">
                          <Button
                            id={`snippet-edit-${snippet.id}`}
                            size="sm"
                            variant="ghost"
                            icon={<PixelIcon name="edit" />}
                            aria-label={`Edit ${snippet.trigger}`}
                            onClick={() => setEditing(snippet.id)}
                          >
                            Edit
                          </Button>
                          <Button size="sm" variant="ghost" icon={<PixelIcon name="trash" />} aria-label={`Remove ${snippet.trigger}`} onClick={() => void remove(snippet)}>
                            Remove
                          </Button>
                        </span>
                      </div>
                      <Panel tone="sunken" className="ml-6 px-3 py-2">
                        <span className="sr-only">FlowShip types: </span>
                        <p className="line-clamp-4 whitespace-pre-wrap text-[14px] leading-5 text-ink">{snippet.expansion}</p>
                      </Panel>
                    </div>
                  )}
                </li>
              ))}
            </ul>
          )}
        </Section>

        <Section title="How matching works">
          <ul className="flex flex-col gap-3">
            {RULES.map((rule) => (
              <li key={rule.title} className="flex items-start gap-3 text-[14px] leading-6">
                <PixelIcon name="check" className="mt-1 shrink-0 text-ink" />
                <p className="text-ink-muted">
                  <span className="font-medium text-ink">{rule.title}</span> {rule.text}
                </p>
              </li>
            ))}
          </ul>
        </Section>
      </div>
    </Screen>
  );
}
