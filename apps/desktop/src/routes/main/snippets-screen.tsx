/*
 * Snippets: say a short phrase, get the full text. The list is a page at a
 * time that fits the window; adding and editing happen in a small dialog, so
 * the list never moves. The matching rules sit with the fields they affect.
 */
import { useEffect, useId, useMemo, useRef, useState, type FormEvent, type RefObject } from 'react';
import { Button } from '@ui/components/button';
import { Dialog } from '@ui/components/dialog';
import { Field, Input, Textarea } from '@ui/components/input';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { bridge } from '@/bridge';
import type { Snippet } from '@/bridge/types';
import { useSnippets } from '@/lib/use-bridge';
import { useMain } from './context';
import { plural } from './format';
import { Screen, ScreenHeader } from './kit';
import { Pager, useFitCount, usePaging } from './pages';
import { RunsWhere } from './runs-where';

const normalize = (trigger: string) => trigger.trim().replace(/\s+/g, ' ');

/** The expansion on one line: its lines joined with a slash. */
const oneLine = (text: string) =>
  text
    .split(/\n+/)
    .map((l) => l.trim())
    .filter(Boolean)
    .join(' / ');

interface DialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  origin: RefObject<HTMLElement | null>;
  /** The snippet being edited; none for a new one. */
  initial?: Snippet;
  existing: readonly Snippet[];
  onSave: (snippet: { id?: string; trigger: string; expansion: string }) => Promise<void>;
}

function SnippetDialog({ open, onOpenChange, origin, initial, existing, onSave }: DialogProps) {
  const [trigger, setTrigger] = useState('');
  const [expansion, setExpansion] = useState('');
  const [errors, setErrors] = useState<{ trigger?: string; expansion?: string }>({});
  const [busy, setBusy] = useState(false);
  const triggerRef = useRef<HTMLInputElement | null>(null);
  const expansionRef = useRef<HTMLTextAreaElement | null>(null);
  const titleId = useId();

  useEffect(() => {
    if (!open) return;
    setTrigger(initial?.trigger ?? '');
    setExpansion(initial?.expansion ?? '');
    setErrors({});
  }, [open, initial]);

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
    <Dialog open={open} onOpenChange={onOpenChange} aria-labelledby={titleId} initialFocus={triggerRef} origin={origin} className="w-[min(520px,100%)]">
      <form onSubmit={save} noValidate className="flex max-h-[calc(100dvh-48px)] flex-col gap-4 overflow-y-auto p-5">
        <h2 id={titleId} className="font-display text-disp-1 text-ink">
          {initial ? `Edit “${initial.trigger}”` : 'New snippet'}
        </h2>
        <Field label="When you say" error={errors.trigger} hint="Whole words, any capitals. The longest trigger wins, so pick a phrase you would not say by accident.">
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
        <Field label="FlowShip types" error={errors.expansion} hint="Exactly as written, line breaks and capitals included.">
          <Textarea
            ref={expansionRef}
            value={expansion}
            autoGrow
            rows={3}
            maxRows={8}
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
          <Button onClick={() => onOpenChange(false)}>Cancel</Button>
        </div>
      </form>
    </Dialog>
  );
}

export function SnippetsScreen() {
  const { notify, dismissNotice, takeRequest, requestToken } = useMain();
  const { snippets, refresh } = useSnippets();
  const [editing, setEditing] = useState<string | null>(null);
  const [said, setSaid] = useState('');
  const [wantId, setWantId] = useState<string | null>(null);
  const newButton = useRef<HTMLButtonElement | null>(null);
  const origin = useRef<HTMLElement | null>(null);
  const listRef = useRef<HTMLUListElement | null>(null);
  const focusAfter = useRef<string | 'new' | null>(null);
  const listId = useId();

  // "Add a snippet" from the command menu.
  useEffect(() => {
    if (takeRequest('snippets')?.action === 'add-snippet') {
      origin.current = newButton.current;
      setEditing('new');
    }
  }, [requestToken, takeRequest]);

  const sorted = useMemo(() => [...snippets].sort((a, b) => a.trigger.localeCompare(b.trigger)), [snippets]);
  const perPage = useFitCount(listRef, { row: 60, reserve: 64 });
  const paging = usePaging(sorted, perPage);
  const { setPage } = paging;

  // After saving, show the page that has the snippet.
  useEffect(() => {
    if (!wantId) return;
    const index = sorted.findIndex((s) => s.id === wantId);
    if (index < 0) return;
    setPage(Math.floor(index / Math.max(1, perPage)) + 1);
    setWantId(null);
  }, [wantId, sorted, perPage, setPage]);

  // After a removal, focus lands on the snippet that took its place, once it is on screen.
  useEffect(() => {
    const target = focusAfter.current;
    if (!target) return;
    if (target === 'new') {
      focusAfter.current = null;
      newButton.current?.focus();
      return;
    }
    const button = listRef.current?.querySelector<HTMLElement>(`[data-snippet-remove="${CSS.escape(target)}"]`);
    if (button) {
      focusAfter.current = null;
      button.focus();
    }
  }, [paging.items]);

  const editingSnippet = editing && editing !== 'new' ? snippets.find((s) => s.id === editing) : undefined;

  const open = (id: string, from: HTMLElement | null) => {
    origin.current = from;
    setEditing(id);
  };

  const save = async (snippet: { id?: string; trigger: string; expansion: string }) => {
    const saved = await bridge.snippets.upsert(snippet);
    refresh();
    setSaid(snippet.id ? `Saved “${saved.trigger}”.` : `Added “${saved.trigger}”.`);
    setWantId(saved.id);
    setEditing(null);
  };

  const remove = async (snippet: Snippet) => {
    const index = sorted.findIndex((s) => s.id === snippet.id);
    focusAfter.current = (sorted[index + 1] ?? sorted[index - 1])?.id ?? 'new';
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
  };

  return (
    <Screen>
      <div data-page-root>
        <ScreenHeader
          title="Snippets"
          marker={<RunsWhere where="local" />}
          actions={
            <Button ref={newButton} variant="primary" size="sm" icon={<PixelIcon name="plus" />} onClick={(event) => open('new', event.currentTarget)}>
              New snippet
            </Button>
          }
        >
          <p>Say a short phrase and FlowShip types the full text.</p>
        </ScreenHeader>

        <section aria-labelledby={listId} className="flex flex-col gap-3">
          <div className="flex min-h-9 flex-wrap items-center justify-between gap-x-4 gap-y-1">
            <div className="flex min-w-0 items-baseline gap-3">
              <h2 id={listId} className="font-display text-disp-1 text-ink">
                Your snippets
              </h2>
              {snippets.length > 0 && <span className="hidden text-[13px] leading-5 text-ink-muted @lg:inline">{plural(snippets.length, 'snippet')}</span>}
            </div>
            <span role="status" className="text-[13px] leading-5 text-ink-muted">
              {said}
            </span>
          </div>

          {/* Always in the page and never below a message, so the rows that fit are measured right from the start. */}
          <ul ref={listRef} aria-labelledby={listId} className="flex flex-col">
            {paging.items.map((snippet) => (
              <li key={snippet.id} className="flex h-15 items-center justify-between gap-4 border-t border-dotted border-rule first:border-t-transparent">
                <div className="flex min-w-0 flex-col">
                  <p className="flex min-w-0 items-center gap-2 text-[15px] leading-6 text-ink">
                    <PixelIcon name="mic" className="shrink-0 text-ink-muted" />
                    <span className="sr-only">When you say </span>
                    <span className="truncate font-medium">“{snippet.trigger}”</span>
                  </p>
                  <p className="truncate pl-6 text-[13px] leading-5 text-ink-muted">
                    <span className="sr-only">FlowShip types: </span>
                    {oneLine(snippet.expansion)}
                  </p>
                </div>
                <span className="flex shrink-0 gap-1">
                  <Button
                    id={`snippet-edit-${snippet.id}`}
                    size="sm"
                    variant="ghost"
                    icon={<PixelIcon name="edit" />}
                    aria-label={`Edit ${snippet.trigger}`}
                    onClick={(event) => open(snippet.id, event.currentTarget)}
                  >
                    Edit
                  </Button>
                  <Button
                    size="sm"
                    variant="ghost"
                    icon={<PixelIcon name="trash" />}
                    aria-label={`Remove ${snippet.trigger}`}
                    data-snippet-remove={snippet.id}
                    onClick={() => void remove(snippet)}
                  >
                    Remove
                  </Button>
                </span>
              </li>
            ))}
          </ul>
          {sorted.length === 0 && <p className="text-[14px] leading-6 text-ink-muted">No snippets yet.</p>}
          <Pager page={paging.page} pageCount={paging.pageCount} onPage={paging.setPage} label="Your snippets" />
        </section>
      </div>

      <SnippetDialog
        open={editing !== null}
        onOpenChange={(next) => {
          if (!next) setEditing(null);
        }}
        origin={origin}
        initial={editingSnippet}
        existing={snippets}
        onSave={save}
      />
    </Screen>
  );
}
