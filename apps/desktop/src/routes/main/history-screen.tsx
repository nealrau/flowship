/*
 * History: every dictation, grouped by day, searchable. The list is the
 * shared HistoryList; the chosen entry opens beside it (or in place of it in
 * a narrow window) with the app, Smart mode's reading, the inserted text,
 * what was heard, the edits applied, copy and delete. Deleting can be undone
 * for a few seconds; Clear all asks first.
 */
import { useCallback, useEffect, useId, useMemo, useRef, useState } from 'react';
import { Button } from '@ui/components/button';
import { Dialog } from '@ui/components/dialog';
import { HistoryList, type HistoryEntry as ListEntry } from '@ui/components/history-list';
import { FrameLayer, type FlowMode } from '@ui/components/pixel';
import { useElementWidth } from '@ui/components/hooks';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { bridge, isNative } from '@/bridge';
import type { HistoryEntry } from '@/bridge/types';
import { useHistory } from '@/lib/use-bridge';
import { useMain } from './context';
import {
  appKindLabel,
  deviceWord,
  editLabel,
  formatDuration,
  formatWhen,
  insertedViaLabel,
  languageName,
  plural,
  pushKeyWords,
  uniqueEdits,
} from './format';
import { CopyButton, LinkButton, Note, Panel, Screen, ScreenHeader, copyText, useFocusAfterRender } from './kit';

const UNDO_MS = 8000;

function listMode(mode: HistoryEntry['mode']): FlowMode {
  if (mode === 'agent') return 'agent';
  if (mode === 'code') return 'code';
  return 'scribe';
}

function excerpt(text: string, max = 60): string {
  const flat = text.replace(/\s+/g, ' ').trim();
  return flat.length > max ? `${flat.slice(0, max - 1).trimEnd()}…` : flat;
}

async function copyEntry(entry: HistoryEntry) {
  await bridge.history.copy(entry.id);
  if (!isNative) await copyText(entry.text);
}

/* ------------------------------------------------------------ detail */

interface DetailProps {
  entry: HistoryEntry;
  onDelete: (entry: HistoryEntry) => void;
  onBack?: () => void;
  headingRef?: (node: HTMLHeadingElement | null) => void;
}

function EntryDetail({ entry, onDelete, onBack, headingRef }: DetailProps) {
  const [showHeard, setShowHeard] = useState(false);
  const headingId = useId();
  const heardId = useId();
  const kind = appKindLabel(entry.appKind);
  const edits = uniqueEdits(entry.edits);
  const sameAsHeard = entry.raw.trim() === entry.text.trim();

  useEffect(() => setShowHeard(false), [entry.id]);

  return (
    <article aria-labelledby={headingId} className="flex flex-col gap-5">
      {onBack && (
        <div>
          <Button variant="ghost" size="sm" icon={<PixelIcon name="chevron-left" />} onClick={onBack}>
            All history
          </Button>
        </div>
      )}

      <header className="flex flex-col gap-2">
        <h2 ref={headingRef} id={headingId} tabIndex={-1} className="flex items-center gap-2 font-display text-disp-1 text-ink">
          <PixelIcon name="app-window" className="shrink-0" />
          {entry.app?.name ?? 'Unknown app'}
        </h2>
        <p className="text-[13px] leading-5 text-ink-muted">
          {formatWhen(entry.createdAt)}
          {entry.mode === 'command' ? '. A voice edit of selected text.' : '.'}
          {kind ? ` Smart mode read this app as ${kind}.` : ''}
        </p>
      </header>

      <Panel className="px-4 py-3">
        <p className="whitespace-pre-wrap text-[15px] leading-6 text-ink">{entry.text}</p>
      </Panel>

      {!sameAsHeard && (
        <div className="flex flex-col gap-2">
          <div>
            <Button
              variant="ghost"
              size="sm"
              aria-expanded={showHeard}
              aria-controls={heardId}
              icon={<PixelIcon name={showHeard ? 'chevron-down' : 'chevron-right'} />}
              onClick={() => setShowHeard((v) => !v)}
            >
              {showHeard ? 'Hide what you said' : 'Show what you said'}
            </Button>
          </div>
          <div id={heardId} hidden={!showHeard}>
            <Panel tone="sunken" className="px-4 py-3">
              <p className="whitespace-pre-wrap text-[15px] leading-6 text-ink-muted">“{entry.raw}”</p>
            </Panel>
          </div>
        </div>
      )}

      {edits.length > 0 && (
        <section aria-labelledby={`${headingId}e`} className="flex flex-col gap-2">
          <h3 id={`${headingId}e`} className="font-pixel text-px-1 text-ink">
            Edits applied
          </h3>
          <ul className="flex flex-col gap-1.5">
            {edits.map((edit) => (
              <li key={edit} className="flex items-start gap-2 text-[14px] leading-5 text-ink">
                <PixelIcon name="check" className="mt-[2px] shrink-0" />
                {editLabel(edit)}
              </li>
            ))}
          </ul>
        </section>
      )}

      <dl className="grid grid-cols-[max-content_1fr] gap-x-4 gap-y-1 text-[13px] leading-5">
        <dt className="text-ink-muted">Length</dt>
        <dd className="text-ink">
          {formatDuration(entry.durationMs)}, {plural(entry.words, 'word')}
        </dd>
        <dt className="text-ink-muted">Language</dt>
        <dd className="text-ink">{languageName(entry.language)}</dd>
        <dt className="text-ink-muted">How it arrived</dt>
        <dd className="text-ink">{insertedViaLabel(entry.insertedVia)}</dd>
      </dl>

      <div className="flex flex-wrap gap-2">
        <CopyButton onCopy={() => copyEntry(entry)} label="Copy text" />
        <Button size="sm" variant="ghost" icon={<PixelIcon name="trash" />} onClick={() => onDelete(entry)}>
          Delete
        </Button>
      </div>
    </article>
  );
}

/* ------------------------------------------------------------ clear all */

function ClearDialog({ open, onOpenChange, count, onClear, origin }: { open: boolean; onOpenChange: (open: boolean) => void; count: number; onClear: () => Promise<void>; origin?: Element | null }) {
  const { system } = useMain();
  const titleId = useId();
  const textId = useId();
  const keepRef = useRef<HTMLButtonElement | null>(null);
  const [busy, setBusy] = useState(false);
  return (
    <Dialog open={open} onOpenChange={onOpenChange} role="alertdialog" aria-labelledby={titleId} aria-describedby={textId} initialFocus={keepRef} origin={origin} className="w-[min(440px,100%)]">
      <div className="flex flex-col gap-4 p-5">
        <h2 id={titleId} className="font-display text-disp-1 text-ink">
          Clear all history?
        </h2>
        <p id={textId} className="text-[14px] leading-6 text-ink-muted">
          This deletes {count === 1 ? 'the one dictation' : `all ${count.toLocaleString()} dictations`} saved on this {deviceWord(system?.platform)}, and it cannot be undone. Your
          dictionary and snippets stay.
        </p>
        <div className="flex flex-wrap justify-end gap-2">
          <Button ref={keepRef} onClick={() => onOpenChange(false)}>
            Keep history
          </Button>
          <Button
            variant="danger"
            loading={busy}
            onClick={async () => {
              setBusy(true);
              try {
                await onClear();
                onOpenChange(false);
              } finally {
                setBusy(false);
              }
            }}
          >
            Clear all
          </Button>
        </div>
      </div>
    </Dialog>
  );
}

/* ------------------------------------------------------------ screen */

export function HistoryScreen() {
  const { settings, system, go, notify, dismissNotice, takeRequest, requestToken } = useMain();
  const [query, setQuery] = useState('');
  const { rows, refresh } = useHistory(query);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [detailOpen, setDetailOpen] = useState(false);
  const [pendingDelete, setPendingDelete] = useState<ReadonlySet<string>>(new Set());
  const [clearOpen, setClearOpen] = useState(false);
  const clearButton = useRef<HTMLButtonElement | null>(null);
  const [loaded, setLoaded] = useState(false);
  const [measure, width] = useElementWidth<HTMLDivElement>();
  const timers = useRef(new Map<string, number>());
  const detailHeading = useRef<HTMLHeadingElement | null>(null);
  const focusDetail = useRef(false);
  const focusLater = useFocusAfterRender();

  const narrow = width > 0 && width < 640;
  const visible = useMemo(() => rows.filter((r) => !pendingDelete.has(r.id)), [rows, pendingDelete]);
  const selected = visible.find((r) => r.id === selectedId) ?? (narrow ? undefined : visible[0]);
  const device = deviceWord(system?.platform);

  useEffect(() => {
    if (rows.length > 0) setLoaded(true);
    const t = window.setTimeout(() => setLoaded(true), 400);
    return () => window.clearTimeout(t);
  }, [rows.length]);

  // Opened from a recent dictation on Home.
  useEffect(() => {
    const request = takeRequest('history');
    if (request?.entryId) {
      setSelectedId(request.entryId);
      setDetailOpen(true);
    }
  }, [requestToken, takeRequest]);

  useEffect(() => {
    if (!focusDetail.current) return;
    focusDetail.current = false;
    detailHeading.current?.focus({ preventScroll: true });
  });

  const listEntries = useMemo<ListEntry[]>(
    () =>
      visible.map((r) => ({
        id: r.id,
        // The row has one line, so the app leads it: "Slack · Hey Ashlee, can we move ...".
        title: [r.app?.name, r.text.replace(/\s+/g, ' ').trim() || 'Empty dictation'].filter(Boolean).join(' · '),
        mode: listMode(r.mode),
        updatedAt: r.createdAt,
        preview: `${r.text} ${r.raw} ${r.app?.name ?? ''}`,
      })),
    [visible],
  );
  const byId = useMemo(() => new Map(visible.map((r) => [r.id, r])), [visible]);

  /* deleting, with a few seconds to undo */

  const commit = useCallback(
    (id: string) => {
      timers.current.delete(id);
      void bridge.history.remove(id).then(() => {
        refresh();
        setPendingDelete((set) => {
          const next = new Set(set);
          next.delete(id);
          return next;
        });
      });
    },
    [refresh],
  );

  useEffect(() => {
    const map = timers.current;
    return () => {
      // Leaving the screen: finish any deletes still waiting for their undo window.
      for (const [id, t] of map) {
        window.clearTimeout(t);
        void bridge.history.remove(id);
      }
      map.clear();
    };
  }, []);

  const remove = (entry: HistoryEntry) => {
    const toastId = `deleted-${entry.id}`;
    const index = visible.findIndex((r) => r.id === entry.id);
    const neighbour = visible[index + 1] ?? visible[index - 1];
    setPendingDelete((set) => new Set(set).add(entry.id));
    if (selected?.id === entry.id) {
      setSelectedId(neighbour?.id ?? null);
      if (narrow) setDetailOpen(false);
    }
    timers.current.set(entry.id, window.setTimeout(() => commit(entry.id), UNDO_MS));
    notify({
      id: toastId,
      kind: 'info',
      title: 'Dictation deleted',
      message: excerpt(entry.text),
      action: {
        label: 'Undo',
        onAction: () => {
          dismissNotice(toastId);
          const t = timers.current.get(entry.id);
          if (t === undefined) {
            notify({ kind: 'info', title: 'Too late to undo', message: 'That dictation was already deleted.' });
            return;
          }
          window.clearTimeout(t);
          timers.current.delete(entry.id);
          setPendingDelete((set) => {
            const next = new Set(set);
            next.delete(entry.id);
            return next;
          });
          setSelectedId(entry.id);
        },
      },
    });
  };

  const clearAll = async () => {
    for (const t of timers.current.values()) window.clearTimeout(t);
    timers.current.clear();
    await bridge.history.clear();
    setPendingDelete(new Set());
    setSelectedId(null);
    setDetailOpen(false);
    refresh();
    notify({ kind: 'success', title: 'History cleared', message: `Nothing is saved on this ${device} now.` });
  };

  const open = (entry: ListEntry) => {
    setSelectedId(entry.id);
    if (narrow) {
      setDetailOpen(true);
      focusDetail.current = true;
    }
  };

  const back = () => {
    const id = selected?.id;
    setDetailOpen(false);
    if (id) focusLater(() => document.querySelector<HTMLElement>(`[data-history-id="${CSS.escape(id)}"]`));
  };

  const days = settings?.historyRetentionDays ?? 30;
  const talkWords = pushKeyWords(settings?.pushKey, system?.platform);

  const list = (
    <HistoryList
      entries={listEntries}
      activeId={narrow ? undefined : selected?.id}
      onSelect={open}
      onCopy={(item) => {
        const entry = byId.get(item.id);
        if (!entry) return;
        void copyEntry(entry).then(() => notify({ kind: 'success', title: 'Copied', message: excerpt(entry.text) }));
      }}
      onDelete={(item) => {
        const entry = byId.get(item.id);
        if (entry) remove(entry);
      }}
      query={query}
      onQueryChange={setQuery}
      loading={!loaded}
      label="Dictations"
      emptyText={`Hold ${talkWords} in any app and start talking. What you say lands here, on this ${device} only.`}
    />
  );

  const detail = selected ? (
    <EntryDetail
      entry={selected}
      onDelete={remove}
      onBack={narrow ? back : undefined}
      headingRef={(node) => {
        detailHeading.current = node;
      }}
    />
  ) : null;

  return (
    <Screen wide>
      <ScreenHeader
        title="History"
        actions={
          <Button ref={clearButton} variant="danger" size="sm" disabled={rows.length === 0} onClick={() => setClearOpen(true)}>
            Clear all
          </Button>
        }
      >
        <p>Everything you dictated, newest first. Select one to see what you said and what FlowShip changed.</p>
        <p className="text-[13px] leading-5">
          {days === 0 ? `Kept on this ${device} until you delete it.` : `Kept on this ${device} for ${plural(days, 'day')}, then deleted on its own.`}{' '}
          <LinkButton onClick={() => go('settings', { section: 'history', focus: true })}>Change how long</LinkButton>
        </p>
      </ScreenHeader>

      <div ref={measure}>
        {narrow ? (
          detailOpen && detail ? (
            detail
          ) : (
            list
          )
        ) : (
          <div className="grid grid-cols-[minmax(240px,320px)_1fr] items-start gap-8">
            {list}
            <div className="sticky top-0 max-h-[calc(100dvh-3rem)] overflow-y-auto p-1">
              {detail ?? (
                <div className="relative isolate flex flex-col gap-1 px-4 py-6">
                  <FrameLayer lg className="[--frame-color:var(--rule)] [--frame-fill:transparent]" />
                  <p className="font-pixel text-px-1 text-ink">Nothing selected</p>
                  <p className="text-[13px] leading-5 text-ink-muted">Pick a dictation on the left to see the details.</p>
                </div>
              )}
            </div>
          </div>
        )}
      </div>

      {pendingDelete.size > 0 && visible.length === 0 && <Note className="mt-6">Deleted. Use Undo in the notice if that was a mistake.</Note>}

      <ClearDialog open={clearOpen} onOpenChange={setClearOpen} count={rows.length} onClear={clearAll} origin={clearButton.current} />
    </Screen>
  );
}
