/*
 * History: every dictation, newest first, searchable, a page at a time. The
 * list is the shared HistoryList, given one page of rows that fits the window
 * (day headings included), with Previous and Next under it. The chosen entry
 * opens beside the list (or in place of it in a narrow window) with the app,
 * Smart mode's reading, the inserted text, what was heard, the edits applied,
 * copy and delete. Deleting can be undone for a few seconds; Clear all asks
 * first.
 */
import { useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type ReactNode, type RefObject } from 'react';
import { Button } from '@ui/components/button';
import { Dialog } from '@ui/components/dialog';
import { fuzzyMatch } from '@ui/components/fuzzy';
import { HistoryList, type HistoryEntry as ListEntry } from '@ui/components/history-list';
import { Input } from '@ui/components/input';
import { type FlowMode } from '@ui/components/pixel';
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
import { CopyButton, LinkButton, Panel, Screen, ScreenHeader, copyText, useFocusAfterRender } from './kit';
import { Pager } from './pages';
import { RunsWhere } from './runs-where';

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

/* ------------------------------------------------------------ paging */

/** Space under the list for the pager (and the gap above it), and the page's own bottom padding. */
const PAGER_SPACE = 40;
const BOTTOM_SPACE = 24;

interface ListMetrics {
  row: number;
  heading: number;
  /** Between rows of one day. */
  rowGap: number;
  /** Between two days. */
  dayGap: number;
}

const startOfDay = (time: number) => {
  const d = new Date(time);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
};
const timeOf = (entry: ListEntry) => new Date(entry.updatedAt).getTime();

/**
 * Splits the list into pages that fit `available` px, the way HistoryList
 * draws them: a heading for each day on the page, then that day's rows.
 */
function paginate(entries: readonly ListEntry[], available: number, m: ListMetrics): ListEntry[][] {
  const pages: ListEntry[][] = [];
  let page: ListEntry[] = [];
  let used = 0;
  let day: number | null = null;
  for (const entry of entries) {
    const d = startOfDay(timeOf(entry));
    const cost = page.length === 0 ? m.heading + m.row : d === day ? m.rowGap + m.row : m.dayGap + m.heading + m.row;
    if (page.length > 0 && used + cost > available) {
      // A new page starts with its own day heading.
      pages.push(page);
      page = [];
      used = m.heading + m.row;
    } else used += cost;
    page.push(entry);
    day = d;
  }
  if (page.length > 0) pages.push(page);
  return pages;
}

interface Room {
  /** From the top of the list to the bottom of the content area. */
  list: number;
  /** From the top of the body (list column, or the entry in a narrow window) to the bottom. */
  body: number;
  metrics: ListMetrics;
}

/**
 * The room left below the list and below the body, and the size of rows and
 * day headings as drawn (larger text makes them taller). Measured again
 * whenever the window or anything on the page changes size.
 */
function useRoom(pageRef: RefObject<HTMLElement | null>, bodyRef: RefObject<HTMLElement | null>, listRef: RefObject<HTMLElement | null>): Room {
  const [room, setRoom] = useState<Room>({ list: 400, body: 460, metrics: { row: 32, heading: 28, rowGap: 1, dayGap: 16 } });
  useLayoutEffect(() => {
    const area = document.getElementById('main-content');
    if (!area) return;
    const below = (node: HTMLElement) => {
      const top = node.getBoundingClientRect().top - area.getBoundingClientRect().top + area.scrollTop;
      return Math.max(0, Math.floor(area.clientHeight - top - BOTTOM_SPACE));
    };
    const measure = () => {
      const list = listRef.current;
      const body = bodyRef.current;
      const rem = parseFloat(getComputedStyle(document.documentElement).fontSize) / 16 || 1;
      setRoom((r) => {
        const metrics: ListMetrics = list
          ? {
              row: list.querySelector('[data-history-row]')?.closest('li')?.getBoundingClientRect().height || 32 * rem,
              heading: list.querySelector('section > h3')?.getBoundingClientRect().height || 28 * rem,
              rowGap: 1,
              dayGap: 16 * rem,
            }
          : r.metrics;
        const next: Room = { list: list ? below(list) : r.list, body: body ? below(body) : r.body, metrics };
        const same =
          next.list === r.list &&
          next.body === r.body &&
          next.metrics.row === r.metrics.row &&
          next.metrics.heading === r.metrics.heading &&
          next.metrics.dayGap === r.metrics.dayGap;
        return same ? r : next;
      });
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(area);
    if (pageRef.current) observer.observe(pageRef.current);
    return () => observer.disconnect();
  }, [pageRef, bodyRef, listRef]);
  return room;
}

/** True while an element's content is taller than the element, so it can take focus and scroll by keyboard. */
function useOverflows(ref: RefObject<HTMLElement | null>, deps: unknown[]): boolean {
  const [over, setOver] = useState(false);
  useLayoutEffect(() => {
    const node = ref.current;
    if (!node) return;
    const check = () => setOver(node.scrollHeight > node.clientHeight + 1);
    check();
    const observer = new ResizeObserver(check);
    observer.observe(node);
    return () => observer.disconnect();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, deps);
  return over;
}

/* ------------------------------------------------------------ detail */

interface DetailProps {
  entry: HistoryEntry;
  onDelete: (entry: HistoryEntry) => void;
  onBack?: () => void;
  headingRef?: (node: HTMLHeadingElement | null) => void;
}

/** A text well that keeps its frame and scrolls inside when the text is long. */
function TextWell({ tone, label, children }: { tone?: 'sunken'; label: string; children: ReactNode }) {
  const ref = useRef<HTMLDivElement | null>(null);
  const over = useOverflows(ref, [children]);
  return (
    <Panel tone={tone} className="flex min-h-12 flex-col">
      <div ref={ref} tabIndex={over ? 0 : undefined} role={over ? 'region' : undefined} aria-label={over ? label : undefined} className="min-h-0 overflow-y-auto px-4 py-3">
        {children}
      </div>
    </Panel>
  );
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
    <article aria-labelledby={headingId} className="flex min-h-0 flex-col gap-4">
      {onBack && (
        <div className="shrink-0">
          <Button variant="ghost" size="sm" icon={<PixelIcon name="chevron-left" />} onClick={onBack}>
            All history
          </Button>
        </div>
      )}

      <header className="flex shrink-0 flex-col gap-1">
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

      <div className="flex min-h-0 flex-col">
        <TextWell label="Inserted text">
          <p className="whitespace-pre-wrap text-[15px] leading-6 text-ink">{entry.text}</p>
        </TextWell>
      </div>

      {!sameAsHeard && (
        <div className={showHeard ? 'flex min-h-0 flex-col gap-2' : 'flex shrink-0 flex-col gap-2'}>
          <div className="shrink-0">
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
          <div id={heardId} hidden={!showHeard} className="flex min-h-0 flex-col">
            <TextWell tone="sunken" label="What you said">
              <p className="whitespace-pre-wrap text-[15px] leading-6 text-ink-muted">“{entry.raw}”</p>
            </TextWell>
          </div>
        </div>
      )}

      {edits.length > 0 && (
        <section aria-labelledby={`${headingId}e`} className="flex shrink-0 flex-col gap-2">
          <h3 id={`${headingId}e`} className="font-pixel text-px-1 text-ink">
            Edits applied
          </h3>
          <ul className="flex flex-wrap gap-x-4 gap-y-1">
            {edits.map((edit) => (
              <li key={edit} className="flex items-start gap-2 text-[14px] leading-5 text-ink">
                <PixelIcon name="check" className="mt-[2px] shrink-0" />
                {editLabel(edit)}
              </li>
            ))}
          </ul>
        </section>
      )}

      <dl className="grid shrink-0 grid-cols-[max-content_1fr] gap-x-4 gap-y-1 text-[13px] leading-5">
        <dt className="text-ink-muted">Length</dt>
        <dd className="text-ink">
          {formatDuration(entry.durationMs)}, {plural(entry.words, 'word')}
        </dd>
        <dt className="text-ink-muted">Language</dt>
        <dd className="text-ink">{languageName(entry.language)}</dd>
        <dt className="text-ink-muted">How it arrived</dt>
        <dd className="text-ink">{insertedViaLabel(entry.insertedVia)}</dd>
      </dl>

      <div className="flex shrink-0 flex-wrap gap-2">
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
  const [page, setPage] = useState(1);
  const [wantId, setWantId] = useState<string | null>(null);
  const clearButton = useRef<HTMLButtonElement | null>(null);
  const searchRef = useRef<HTMLInputElement | null>(null);
  const pageRef = useRef<HTMLDivElement | null>(null);
  const bodyRef = useRef<HTMLDivElement | null>(null);
  const listRef = useRef<HTMLDivElement | null>(null);
  const [loaded, setLoaded] = useState(false);
  const [measure, width] = useElementWidth<HTMLDivElement>();
  const timers = useRef(new Map<string, number>());
  const detailHeading = useRef<HTMLHeadingElement | null>(null);
  const focusDetail = useRef(false);
  /** An entry asked for from elsewhere (Home): focus it once it is on screen. */
  const focusRequested = useRef<string | null>(null);
  const focusLater = useFocusAfterRender();
  const room = useRoom(pageRef, bodyRef, listRef);

  const narrow = width > 0 && width < 640;
  const visible = useMemo(() => rows.filter((r) => !pendingDelete.has(r.id)), [rows, pendingDelete]);
  const device = deviceWord(system?.platform);

  useEffect(() => {
    if (rows.length > 0) setLoaded(true);
    const t = window.setTimeout(() => setLoaded(true), 400);
    return () => window.clearTimeout(t);
  }, [rows.length]);

  // Opened from a recent dictation on Home: show it, on the page that has it.
  useEffect(() => {
    const request = takeRequest('history');
    if (request?.entryId) {
      setSelectedId(request.entryId);
      setDetailOpen(true);
      setWantId(request.entryId);
      focusRequested.current = request.entryId;
    }
  }, [requestToken, takeRequest]);

  useEffect(() => {
    if (focusDetail.current) {
      focusDetail.current = false;
      detailHeading.current?.focus({ preventScroll: true });
    }
    // Arrived for one entry: its details in a narrow window, its row beside them otherwise.
    const asked = focusRequested.current;
    if (!asked || width === 0) return;
    const target = narrow ? detailHeading.current : document.querySelector<HTMLElement>(`[data-history-id="${CSS.escape(asked)}"]`);
    if (target) {
      focusRequested.current = null;
      target.focus({ preventScroll: true });
    }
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

  /* one page at a time: newest first, matched the way HistoryList matches */

  const q = query.trim();
  const matching = useMemo(() => {
    const sorted = [...listEntries].sort((a, b) => timeOf(b) - timeOf(a));
    if (!q) return sorted;
    const needle = q.toLowerCase();
    return sorted.filter((e) => fuzzyMatch(q, e.title) || e.preview?.toLowerCase().includes(needle));
  }, [listEntries, q]);
  const pages = useMemo(() => {
    const whole = paginate(matching, room.list, room.metrics);
    return whole.length > 1 ? paginate(matching, room.list - PAGER_SPACE, room.metrics) : whole;
  }, [matching, room.list, room.metrics]);
  const pageCount = Math.max(1, pages.length);
  const current = Math.min(page, pageCount);
  const pageEntries = pages[current - 1] ?? [];

  // A new search starts at the first page.
  useEffect(() => setPage(1), [q]);

  useEffect(() => {
    if (!wantId) return;
    const index = pages.findIndex((p) => p.some((e) => e.id === wantId));
    if (index >= 0) {
      setPage(index + 1);
      setWantId(null);
    } else if (loaded && !visible.some((r) => r.id === wantId)) setWantId(null);
  }, [wantId, pages, loaded, visible]);

  const selected = (selectedId ? byId.get(selectedId) : undefined) ?? (narrow ? undefined : byId.get(pageEntries[0]?.id ?? ''));

  const turn = (next: number) => {
    setPage(next);
    // Wide: the entry beside the list follows the page.
    if (!narrow) setSelectedId(null);
  };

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
          setWantId(entry.id);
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
    setPage(1);
    refresh();
    notify({ kind: 'success', title: 'History cleared' });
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
  const count = matching.length;

  const search = (
    <div className="flex flex-col">
      <Input
        ref={searchRef}
        type="search"
        aria-label="Search dictations"
        placeholder="Search by app or words you said"
        value={query}
        onChange={(event) => setQuery(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === 'Escape' && query) {
            event.preventDefault();
            setQuery('');
          } else if (event.key === 'ArrowDown') {
            event.preventDefault();
            listRef.current?.querySelector<HTMLElement>('[data-history-row]')?.focus();
          }
        }}
        leading={<PixelIcon name="search" />}
        trailing={
          q ? (
            <span aria-hidden className="font-pixel text-px-1 whitespace-nowrap text-ink-faint">
              {count} {count === 1 ? 'match' : 'matches'}
            </span>
          ) : (
            <span aria-hidden className="font-pixel text-px-1 text-ink-faint">
              /
            </span>
          )
        }
      />
      <span aria-live="polite" className="sr-only">
        {q ? `${count} ${count === 1 ? 'match' : 'matches'}` : ''}
      </span>
    </div>
  );

  const list = (
    <div className="flex min-w-0 flex-col gap-3">
      {search}
      <div
        ref={listRef}
        onKeyDown={(event) => {
          // "/" jumps back to the search, as in the list on its own.
          if (event.key === '/' && !(event.target as HTMLElement).matches('input, textarea')) {
            event.preventDefault();
            searchRef.current?.focus();
          }
        }}
      >
        {q && loaded && count === 0 ? (
          <p className="px-2 py-6 text-[14px] leading-5 text-ink-muted">Nothing matches “{q}”.</p>
        ) : (
          <HistoryList
            entries={pageEntries}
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
            searchable={false}
            query={query}
            loading={!loaded}
            label="Dictations"
            emptyText={`Hold ${talkWords} in any app and talk. Dictations stay on this ${device}.`}
          />
        )}
      </div>
      <Pager page={current} pageCount={pageCount} onPage={turn} label="History" />
    </div>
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
      <div ref={pageRef} data-page-root>
        <ScreenHeader
          title="History"
          marker={<RunsWhere where="local" />}
          actions={
            <Button ref={clearButton} variant="danger" size="sm" disabled={rows.length === 0} onClick={() => setClearOpen(true)}>
              Clear all
            </Button>
          }
        >
          <p className="text-[13px] leading-5">
            {days === 0 ? `Kept on this ${device} until you delete it.` : `Kept on this ${device} for ${plural(days, 'day')}, then deleted.`}{' '}
            <LinkButton onClick={() => go('settings', { section: 'privacy', page: 'history', focus: true })}>Change</LinkButton>
          </p>
        </ScreenHeader>

        <div
          ref={(node) => {
            bodyRef.current = node;
            measure(node);
          }}
        >
          {narrow ? (
            detailOpen && detail ? (
              <div className="flex min-h-0 flex-col overflow-y-auto p-1" style={{ maxHeight: room.body }}>
                {detail}
              </div>
            ) : (
              list
            )
          ) : (
            <div className="grid grid-cols-[minmax(240px,320px)_1fr] items-start gap-8">
              {list}
              {detail && (
                <div className="flex min-h-0 flex-col overflow-y-auto p-1" style={{ maxHeight: room.body }}>
                  {detail}
                </div>
              )}
            </div>
          )}
        </div>
      </div>

      <ClearDialog open={clearOpen} onOpenChange={setClearOpen} count={rows.length} onClear={clearAll} origin={clearButton.current} />
    </Screen>
  );
}
