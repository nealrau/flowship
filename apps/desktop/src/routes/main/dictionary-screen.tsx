/*
 * Dictionary: words FlowShip should always spell your way, with an optional
 * "heard as" replacement. Words you add and words FlowShip learned from your
 * corrections share one list, newest first, a page at a time that fits the
 * window. Adding happens in a small dialog, so the list never moves.
 */
import { useEffect, useId, useMemo, useRef, useState, type FormEvent, type RefObject } from 'react';
import { Button } from '@ui/components/button';
import { Dialog } from '@ui/components/dialog';
import { Field, Input } from '@ui/components/input';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { bridge } from '@/bridge';
import type { DictionaryEntry } from '@/bridge/types';
import { useDictionary } from '@/lib/use-bridge';
import { DICTIONARY_CHANGED, useMain } from './context';
import { LinkButton, Screen, ScreenHeader } from './kit';
import { plural } from './format';
import { Pager, useFitCount, usePaging } from './pages';
import { RunsWhere } from './runs-where';

function describe(entry: DictionaryEntry): string {
  const date = new Intl.DateTimeFormat(undefined, { month: 'short', day: 'numeric' }).format(new Date(entry.createdAt));
  const when = entry.source === 'learned' ? `Learned from your correction, ${date}` : `Added ${date}`;
  return entry.heardAs ? `Replaces “${entry.heardAs}”. ${when}.` : `${when}.`;
}

/* ------------------------------------------------------------ add */

function AddWordDialog({
  open,
  onOpenChange,
  origin,
  entries,
  onAdded,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  origin: RefObject<HTMLElement | null>;
  entries: readonly DictionaryEntry[];
  onAdded: (term: string) => void;
}) {
  const [term, setTerm] = useState('');
  const [heardAs, setHeardAs] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [said, setSaid] = useState('');
  const termRef = useRef<HTMLInputElement | null>(null);
  const titleId = useId();

  useEffect(() => {
    if (!open) return;
    setTerm('');
    setHeardAs('');
    setError(null);
    setSaid('');
  }, [open]);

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
      onAdded(t);
      termRef.current?.focus();
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange} aria-labelledby={titleId} initialFocus={termRef} origin={origin} className="w-[min(520px,100%)]">
      <form onSubmit={add} noValidate className="@container flex flex-col gap-4 p-5">
        <h2 id={titleId} className="font-display text-disp-1 text-ink">
          Add a word
        </h2>
        <div className="grid items-start gap-4 @md:grid-cols-2">
          <Field label="Word or phrase" hint="Capitals count." error={error ?? undefined}>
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
          <Field label="Heard as (optional)" hint="What FlowShip mishears. It becomes your word.">
            <Input value={heardAs} autoComplete="off" spellCheck={false} placeholder="Ashley" onChange={(event) => setHeardAs(event.target.value)} />
          </Field>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Button type="submit" variant="primary" icon={<PixelIcon name="plus" />} loading={busy}>
            Add
          </Button>
          <Button onClick={() => onOpenChange(false)}>Done</Button>
          <span role="status" className="min-w-0 text-[13px] leading-5 text-ink-muted">
            {said}
          </span>
        </div>
      </form>
    </Dialog>
  );
}

/* ------------------------------------------------------------ screen */

export function DictionaryScreen() {
  const { settings, go, notify, dismissNotice, takeRequest, requestToken } = useMain();
  const { entries, refresh } = useDictionary();
  const [filter, setFilter] = useState('');
  const [adding, setAdding] = useState(false);
  const addButton = useRef<HTMLButtonElement | null>(null);
  const listRef = useRef<HTMLUListElement | null>(null);
  const focusAfter = useRef<string | 'add' | null>(null);
  const wordsId = useId();

  useEffect(() => {
    const onChange = () => refresh();
    window.addEventListener(DICTIONARY_CHANGED, onChange);
    return () => window.removeEventListener(DICTIONARY_CHANGED, onChange);
  }, [refresh]);

  // "Add a word to the dictionary" from the command menu.
  useEffect(() => {
    if (takeRequest('dictionary')?.action === 'add-word') setAdding(true);
  }, [requestToken, takeRequest]);

  const sorted = useMemo(() => [...entries].sort((a, b) => new Date(b.createdAt).getTime() - new Date(a.createdAt).getTime()), [entries]);
  const needle = filter.trim().toLowerCase();
  const shown = useMemo(() => (needle ? sorted.filter((e) => `${e.term} ${e.heardAs ?? ''}`.toLowerCase().includes(needle)) : sorted), [sorted, needle]);
  const learned = entries.filter((e) => e.source === 'learned').length;

  const perPage = useFitCount(listRef, { row: 60, reserve: 64 });
  const paging = usePaging(shown, perPage, needle);

  // After a removal, focus lands on the word that took its place, once it is on screen.
  useEffect(() => {
    const target = focusAfter.current;
    if (!target) return;
    if (target === 'add') {
      focusAfter.current = null;
      addButton.current?.focus();
      return;
    }
    const button = listRef.current?.querySelector<HTMLElement>(`[data-word-remove="${CSS.escape(target)}"]`);
    if (button) {
      focusAfter.current = null;
      button.focus();
    }
  }, [paging.items]);

  const remove = async (entry: DictionaryEntry) => {
    const index = shown.findIndex((e) => e.id === entry.id);
    focusAfter.current = (shown[index + 1] ?? shown[index - 1])?.id ?? 'add';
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
      <div data-page-root>
        <ScreenHeader
          title="Dictionary"
          marker={<RunsWhere where="local" />}
          actions={
            <Button ref={addButton} variant="primary" size="sm" icon={<PixelIcon name="plus" />} onClick={() => setAdding(true)}>
              Add a word
            </Button>
          }
        >
          <p className="text-[13px] leading-5">
            Words you correct right after dictating are added here. Learning is {learning ? 'on' : 'off'}.{' '}
            <LinkButton onClick={() => go('settings', { section: 'dictation', page: 'cleanup', focus: true })}>Change</LinkButton>
          </p>
        </ScreenHeader>

        <section aria-labelledby={wordsId} className="flex flex-col gap-3">
          <div className="flex min-h-9 flex-wrap items-center justify-between gap-x-4 gap-y-2">
            <div className="flex min-w-0 items-baseline gap-3">
              <h2 id={wordsId} className="font-display text-disp-1 text-ink">
                Your words
              </h2>
              {entries.length > 0 && (
                <span className="hidden text-[13px] leading-5 text-ink-muted @lg:inline">
                  {plural(entries.length, 'word')}
                  {learned ? `, ${learned} learned` : ''}
                </span>
              )}
            </div>
            {entries.length > 6 && (
              <Input
                type="search"
                aria-label="Filter your words"
                placeholder="Filter"
                value={filter}
                onChange={(event) => setFilter(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key === 'Escape' && filter) {
                    event.preventDefault();
                    setFilter('');
                  }
                }}
                leading={<PixelIcon name="search" />}
                wrapperClassName="w-48"
              />
            )}
          </div>

          {/* Always in the page and never below a message, so the rows that fit are measured right from the start. */}
          <ul ref={listRef} aria-labelledby={wordsId} className="flex flex-col">
            {paging.items.map((entry) => (
              <li key={entry.id} className="flex h-15 items-center justify-between gap-4 border-t border-dotted border-rule first:border-t-transparent">
                <div className="flex min-w-0 flex-col">
                  <span className="truncate text-[15px] leading-6 font-medium text-ink">{entry.term}</span>
                  <span className="truncate text-[13px] leading-5 text-ink-muted">{describe(entry)}</span>
                </div>
                <Button
                  size="sm"
                  variant="ghost"
                  icon={<PixelIcon name="trash" />}
                  aria-label={`Remove ${entry.term}`}
                  data-word-remove={entry.id}
                  onClick={() => void remove(entry)}
                >
                  Remove
                </Button>
              </li>
            ))}
          </ul>
          {entries.length === 0 ? (
            <p className="text-[14px] leading-6 text-ink-muted">No words yet.</p>
          ) : shown.length === 0 ? (
            <p className="text-[14px] leading-6 text-ink-muted">Nothing matches “{filter.trim()}”.</p>
          ) : null}
          <Pager page={paging.page} pageCount={paging.pageCount} onPage={paging.setPage} label="Your words" />
        </section>
      </div>

      <AddWordDialog
        open={adding}
        onOpenChange={setAdding}
        origin={addButton}
        entries={entries}
        onAdded={() => {
          refresh();
          // The newest word is first: show it.
          paging.setPage(1);
          if (filter) setFilter('');
        }}
      />
    </Screen>
  );
}
