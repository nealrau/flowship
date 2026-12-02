/*
 * Dictionary: words FlowShip should always spell your way, with an optional
 * "heard as" replacement. Words you add and words FlowShip learned from your
 * corrections share one list; learned ones say so in their line of text.
 */
import { useEffect, useMemo, useRef, useState, type FormEvent } from 'react';
import { Button } from '@ui/components/button';
import { Field, Input } from '@ui/components/input';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { bridge } from '@/bridge';
import type { DictionaryEntry } from '@/bridge/types';
import { useDictionary } from '@/lib/use-bridge';
import { DICTIONARY_CHANGED, useMain } from './context';
import { LinkButton, Panel, Rule, Screen, ScreenHeader, Section } from './kit';
import { plural } from './format';

function describe(entry: DictionaryEntry): string {
  const parts: string[] = [];
  if (entry.heardAs) parts.push(`Replaces “${entry.heardAs}”.`);
  const date = new Intl.DateTimeFormat(undefined, { month: 'short', day: 'numeric' }).format(new Date(entry.createdAt));
  parts.push(entry.source === 'learned' ? `Learned from your correction on ${date}.` : `Added by you on ${date}.`);
  return parts.join(' ');
}

export function DictionaryScreen() {
  const { settings, go, notify, dismissNotice, takeRequest, requestToken } = useMain();
  const { entries, refresh } = useDictionary();
  const [term, setTerm] = useState('');
  const [heardAs, setHeardAs] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [filter, setFilter] = useState('');
  const [busy, setBusy] = useState(false);
  const [said, setSaid] = useState('');
  const termRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    const onChange = () => refresh();
    window.addEventListener(DICTIONARY_CHANGED, onChange);
    return () => window.removeEventListener(DICTIONARY_CHANGED, onChange);
  }, [refresh]);

  // "Add a word to the dictionary" from the command menu.
  useEffect(() => {
    if (takeRequest('dictionary')?.action === 'add-word') termRef.current?.focus();
  }, [requestToken, takeRequest]);

  const sorted = useMemo(() => [...entries].sort((a, b) => new Date(b.createdAt).getTime() - new Date(a.createdAt).getTime()), [entries]);
  const needle = filter.trim().toLowerCase();
  const shown = needle ? sorted.filter((e) => `${e.term} ${e.heardAs ?? ''}`.toLowerCase().includes(needle)) : sorted;
  const learned = entries.filter((e) => e.source === 'learned').length;

  const add = async (event: FormEvent) => {
    event.preventDefault();
    const t = term.trim();
    const h = heardAs.trim();
    if (!t) {
      setError('Type the word or phrase first.');
      termRef.current?.focus();
      return;
    }
    const duplicate = entries.find((e) => e.term.toLowerCase() === t.toLowerCase() && (e.heardAs ?? '').toLowerCase() === h.toLowerCase());
    if (duplicate) {
      setError(`“${duplicate.term}” is already in your dictionary.`);
      termRef.current?.focus();
      return;
    }
    setBusy(true);
    try {
      await bridge.dictionary.upsert({ term: t, heardAs: h || undefined, source: 'manual' });
      setTerm('');
      setHeardAs('');
      setError(null);
      setSaid(`Added “${t}”.`);
      refresh();
      termRef.current?.focus();
    } finally {
      setBusy(false);
    }
  };

  const remove = async (entry: DictionaryEntry) => {
    await bridge.dictionary.remove(entry.id);
    refresh();
    const id = `dictionary-${entry.id}`;
    notify({
      id,
      kind: 'info',
      title: `Removed “${entry.term}”`,
      message: entry.heardAs ? `It replaced “${entry.heardAs}”.` : undefined,
      action: {
        label: 'Undo',
        onAction: () => {
          dismissNotice(id);
          void bridge.dictionary.upsert({ term: entry.term, heardAs: entry.heardAs, source: entry.source }).then(refresh);
        },
      },
    });
  };

  const learning = settings?.learnCorrections ?? true;

  return (
    <Screen>
      <ScreenHeader title="Dictionary">
        <p>Names, brands, and words FlowShip should always spell your way.</p>
        <p className="text-[13px] leading-5">
          FlowShip also learns on its own: when you fix the spelling of a word right after dictating, the fixed word is added here. Learning is{' '}
          {learning ? 'on' : 'off'}. <LinkButton onClick={() => go('settings', { section: 'cleanup', focus: true })}>Change</LinkButton>
        </p>
      </ScreenHeader>

      <div className="flex flex-col gap-12">
        <Section title="Add a word" description="Spell it exactly as you want it typed. Capitals count.">
          <Panel className="p-4">
            <form onSubmit={add} noValidate className="flex flex-col gap-4">
              <div className="grid items-start gap-4 @lg:grid-cols-2">
                <Field label="Word or phrase" error={error ?? undefined}>
                  <Input
                    ref={termRef}
                    value={term}
                    autoComplete="off"
                    spellCheck={false}
                    placeholder="Ashlee"
                    onChange={(event) => {
                      setTerm(event.target.value);
                      if (error) setError(null);
                    }}
                  />
                </Field>
                <Field label="Heard as (optional)" hint="Only if FlowShip keeps hearing it as something else. That gets replaced with your word.">
                  <Input value={heardAs} autoComplete="off" spellCheck={false} placeholder="Ashley" onChange={(event) => setHeardAs(event.target.value)} />
                </Field>
              </div>
              <div className="flex flex-wrap items-center gap-3">
                <Button type="submit" variant="primary" icon={<PixelIcon name="plus" />} loading={busy}>
                  Add to dictionary
                </Button>
                <span role="status" className="text-[13px] leading-5 text-ink-muted">
                  {said}
                </span>
              </div>
            </form>
          </Panel>
        </Section>

        <Section
          title="Your words"
          description={
            entries.length === 0
              ? undefined
              : `${plural(entries.length, 'word')}${learned ? `, ${learned} learned from your corrections` : ''}. Newest first.`
          }
          actions={
            entries.length > 6 ? (
              <Input
                type="search"
                aria-label="Filter your words"
                placeholder="Filter"
                value={filter}
                onChange={(event) => setFilter(event.target.value)}
                leading={<PixelIcon name="search" />}
                wrapperClassName="w-48"
              />
            ) : undefined
          }
        >
          {entries.length === 0 ? (
            <p className="text-[14px] leading-6 text-ink-muted">No words yet. Start with names you say often: people, places, and products.</p>
          ) : shown.length === 0 ? (
            <p className="text-[14px] leading-6 text-ink-muted">Nothing matches “{filter.trim()}”.</p>
          ) : (
            <ul className="flex flex-col">
              {shown.map((entry, i) => (
                <li key={entry.id}>
                  {i > 0 && <Rule />}
                  <div className="flex items-center justify-between gap-4 py-3">
                    <div className="flex min-w-0 flex-col gap-0.5">
                      <span className="truncate text-[15px] leading-6 font-medium text-ink">{entry.term}</span>
                      <span className="text-[13px] leading-5 text-ink-muted">{describe(entry)}</span>
                    </div>
                    <Button size="sm" variant="ghost" icon={<PixelIcon name="trash" />} aria-label={`Remove ${entry.term}`} onClick={() => void remove(entry)}>
                      Remove
                    </Button>
                  </div>
                </li>
              ))}
            </ul>
          )}
        </Section>
      </div>
    </Screen>
  );
}
