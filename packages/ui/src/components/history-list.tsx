/*
 * HistoryList: everything you dictated or asked for, grouped by day, with
 * search.
 *
 * Adapted from "Thread List" by aadixc0de on 21st.dev (from chatcn,
 * https://21st.dev/@aadixc0de/components/thread-list, https://chatcn.dev).
 * Kept: grouping by last activity with Pinned first and a fixed `now` for
 * stable demos; labelled groups (section + heading); a roving list where only
 * one row is in the tab order, arrows and Home and End move between rows, and
 * a MutationObserver keeps the tab stop valid as rows change; F2 and double
 * click rename in place (Enter keeps, Escape cancels, blur keeps, IME safe)
 * and focus returns to the row; Delete and Cmd+Backspace delete; the current
 * entry carries aria-current; per-row status (running, needs input, failed,
 * unread) with spoken labels; matched letters emphasized from a filter; a
 * static skeleton with no shimmer. Changed for FlowShip: groups are days
 * (Today, Yesterday, then the date) instead of 7 and 30 day buckets; a search
 * field filters by fuzzy title match or by text in the transcript; each row
 * shows its mode's mark and time; Base UI's menu is replaced by copy, rename
 * and delete buttons that appear on hover or focus and share the row's tab
 * stop; lucide-style icons become FlowShip pixel icons; the gradient fade at the
 * end of long titles becomes a plain ellipsis; rounded rows become a sunken
 * fill with a 2 px ink bar for the current entry.
 */
import { useCallback, useId, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import { cn } from './cn';
import { PixelIcon } from '../icons/PixelIcon';
import { Button } from './button';
import { Highlighted, fuzzyMatch } from './fuzzy';
import { Input } from './input';
import { FrameLayer, MODE_LABEL, ModeMark, PixelGlyph, PixelSpinner, type FlowMode } from './pixel';
import { useControllableState } from './hooks';

export type HistoryStatus = 'idle' | 'running' | 'needs-input' | 'failed' | 'unread';

export interface HistoryEntry {
  id: string;
  title: string;
  mode: FlowMode;
  /** Last activity. Sorts and groups the list. */
  updatedAt: Date | number | string;
  /** The transcript or task text, searched but not shown in the row. */
  preview?: string;
  pinned?: boolean;
  status?: HistoryStatus;
}

export interface HistoryGroup<T extends HistoryEntry = HistoryEntry> {
  id: string;
  label: string;
  entries: T[];
}

export interface GroupByDayOptions {
  /** Reference time for Today and Yesterday. Pass a fixed date for stable demos and tests. */
  now?: Date | number;
  /** Put pinned entries in their own group at the top. Default true. */
  pinnedFirst?: boolean;
  /** BCP 47 locale for dates. Defaults to the browser's. */
  locale?: string;
  labels?: Partial<Record<'pinned' | 'today' | 'yesterday', string>>;
}

const toTime = (value: HistoryEntry['updatedAt']) => (value instanceof Date ? value.getTime() : new Date(value).getTime());
function startOfDay(time: number) {
  const d = new Date(time);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
}

/** Newest first, one group per calendar day: Pinned, Today, Yesterday, then "Monday, November 30". */
export function groupHistoryByDay<T extends HistoryEntry>(entries: readonly T[], { now = Date.now(), pinnedFirst = true, locale, labels = {} }: GroupByDayOptions = {}): HistoryGroup<T>[] {
  const today = startOfDay(typeof now === 'number' ? now : now.getTime());
  const yesterday = startOfDay(today - 1);
  const year = new Date(today).getFullYear();
  const groups = new Map<string, HistoryGroup<T>>();
  const add = (id: string, label: string, entry: T) => {
    let group = groups.get(id);
    if (!group) groups.set(id, (group = { id, label, entries: [] }));
    group.entries.push(entry);
  };
  if (pinnedFirst) groups.set('pinned', { id: 'pinned', label: labels.pinned ?? 'Pinned', entries: [] });
  for (const entry of [...entries].sort((a, b) => toTime(b.updatedAt) - toTime(a.updatedAt))) {
    if (pinnedFirst && entry.pinned) {
      add('pinned', labels.pinned ?? 'Pinned', entry);
      continue;
    }
    const day = startOfDay(toTime(entry.updatedAt));
    if (day === today) add('today', labels.today ?? 'Today', entry);
    else if (day === yesterday) add('yesterday', labels.yesterday ?? 'Yesterday', entry);
    else {
      const date = new Date(day);
      const label = new Intl.DateTimeFormat(locale, { weekday: 'long', month: 'long', day: 'numeric', year: date.getFullYear() === year ? undefined : 'numeric' }).format(date);
      add(`day-${day}`, label, entry);
    }
  }
  return [...groups.values()].filter((g) => g.entries.length > 0);
}

/* ----------------------------------------------------------------- status */

const STATUS_LABEL: Record<Exclude<HistoryStatus, 'idle'>, string> = {
  running: 'Running',
  'needs-input': 'Needs your input',
  failed: 'Failed',
  unread: 'Unread',
};

export function HistoryStatusMark({ status = 'idle' }: { status?: HistoryStatus }) {
  if (status === 'idle') return null;
  return (
    <span className="grid size-4 shrink-0 place-items-center text-ink">
      {status === 'running' && <PixelSpinner />}
      {status === 'needs-input' && <PixelIcon name="help" />}
      {status === 'failed' && (
        <span className="relative isolate grid size-4 place-items-center text-on-mark">
          <FrameLayer className="[--frame-fill:var(--mark)]" />
          <PixelGlyph name="bang" />
        </span>
      )}
      {status === 'unread' && <PixelGlyph name="dot" />}
      <span className="sr-only">{STATUS_LABEL[status]}</span>
    </span>
  );
}

/* ------------------------------------------------------------------- rows */

function RenameField({ initial, onCommit, onCancel }: { initial: string; onCommit: (title: string) => void; onCancel: () => void }) {
  const [value, setValue] = useState(initial);
  const ref = useRef<HTMLInputElement | null>(null);
  const done = useRef(false);
  const composing = useRef(false);
  useLayoutEffect(() => {
    ref.current?.focus({ preventScroll: true });
    ref.current?.select();
  }, []);
  const commit = () => {
    if (done.current) return;
    done.current = true;
    const next = value.trim();
    if (next && next !== initial) onCommit(next);
    else onCancel();
  };
  return (
    <Input
      ref={ref}
      aria-label="Title"
      value={value}
      maxLength={200}
      onChange={(event) => setValue(event.target.value)}
      onCompositionStart={() => {
        composing.current = true;
      }}
      onCompositionEnd={() => {
        window.setTimeout(() => {
          composing.current = false;
        }, 0);
      }}
      onKeyDown={(event) => {
        event.stopPropagation();
        if (event.nativeEvent.isComposing || composing.current) return;
        if (event.key === 'Enter') {
          event.preventDefault();
          commit();
        } else if (event.key === 'Escape') {
          event.preventDefault();
          done.current = true;
          onCancel();
        }
      }}
      onBlur={commit}
    />
  );
}

interface RowProps {
  entry: HistoryEntry;
  active: boolean;
  indices?: readonly number[];
  time: string;
  onSelect?: () => void;
  onRename?: (title: string) => void;
  onDelete?: () => void;
  onCopy?: () => void;
}

function HistoryRow({ entry, active, indices, time, onSelect, onRename, onDelete, onCopy }: RowProps) {
  const [renaming, setRenaming] = useState(false);
  const rowRef = useRef<HTMLButtonElement | null>(null);
  const finish = () => {
    setRenaming(false);
    requestAnimationFrame(() => rowRef.current?.focus({ preventScroll: true }));
  };
  const hasActions = Boolean(onCopy || onRename || onDelete);

  const onRowKeyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    if (event.key === 'F2' && onRename) {
      event.preventDefault();
      setRenaming(true);
    } else if ((event.key === 'Delete' || (event.key === 'Backspace' && (event.metaKey || event.ctrlKey))) && onDelete) {
      event.preventDefault();
      onDelete();
    }
  };

  if (renaming) {
    return (
      <li className="relative min-w-0 py-px">
        <RenameField
          initial={entry.title}
          onCommit={(title) => {
            onRename?.(title);
            finish();
          }}
          onCancel={finish}
        />
      </li>
    );
  }

  return (
    <li className="group/row relative min-w-0">
      <button
        ref={rowRef}
        type="button"
        data-history-row=""
        data-history-id={entry.id}
        aria-current={active ? 'true' : undefined}
        tabIndex={-1}
        onClick={onSelect}
        onKeyDown={onRowKeyDown}
        onDoubleClick={
          onRename
            ? (event) => {
                event.preventDefault();
                setRenaming(true);
              }
            : undefined
        }
        className={cn(
          'relative flex h-8 w-full min-w-0 cursor-pointer items-center gap-2 pl-2 text-left text-[14px] leading-5 text-ink select-none',
          'hover:bg-paper-sunken focus-visible:-outline-offset-2',
          active && 'bg-paper-sunken before:absolute before:inset-y-1 before:left-0 before:w-0.5 before:bg-ink',
          hasActions ? 'pr-2' : 'pr-2',
        )}
      >
        <ModeMark mode={entry.mode} />
        <span className="sr-only">{MODE_LABEL[entry.mode]}: </span>
        <span className="min-w-0 flex-1 truncate">
          <Highlighted text={entry.title} indices={indices} restClassName={indices?.length ? 'text-ink-muted' : undefined} matchClassName="text-ink" />
        </span>
        <HistoryStatusMark status={entry.status} />
        <span className="shrink-0 font-pixel text-px-1 text-ink-faint">{time}</span>
      </button>
      {hasActions && (
        <span className="absolute inset-y-0 right-0 flex items-center gap-1 bg-paper-sunken pr-1 pl-2 opacity-0 group-focus-within/row:opacity-100 group-hover/row:opacity-100">
          {onCopy && (
            <Button size="icon-sm" variant="ghost" data-history-action="" tabIndex={-1} aria-label={`Copy ${entry.title}`} onClick={onCopy}>
              <PixelIcon name="copy" />
            </Button>
          )}
          {onRename && (
            <Button size="icon-sm" variant="ghost" data-history-action="" tabIndex={-1} aria-label={`Rename ${entry.title}`} aria-keyshortcuts="F2" onClick={() => setRenaming(true)}>
              <PixelIcon name="edit" />
            </Button>
          )}
          {onDelete && (
            <Button size="icon-sm" variant="ghost" data-history-action="" tabIndex={-1} aria-label={`Delete ${entry.title}`} aria-keyshortcuts="Delete" onClick={onDelete}>
              <PixelIcon name="trash" />
            </Button>
          )}
        </span>
      )}
    </li>
  );
}

/* --------------------------------------------------------------- skeleton */

const SKELETON = [72, 54, 86, 61, 78, 45];

export function HistoryListSkeleton({ rows = 6, className }: { rows?: number; className?: string }) {
  return (
    <div role="status" aria-label="Loading history" className={cn('flex flex-col', className)}>
      <span className="flex h-7 items-center px-2">
        <span className="block h-2 w-14 bg-rule" />
      </span>
      {Array.from({ length: rows }, (_, i) => (
        <span key={i} className="flex h-8 items-center gap-2 px-2">
          <span className="block size-[14px] bg-rule" />
          <span className="block h-2 bg-rule" style={{ width: `${SKELETON[i % SKELETON.length]}%` }} />
        </span>
      ))}
    </div>
  );
}

/* ------------------------------------------------------------------- list */

const ROW = '[data-history-row]';

export interface HistoryListProps {
  entries: readonly HistoryEntry[];
  /** The entry shown in the detail view. */
  activeId?: string;
  onSelect?: (entry: HistoryEntry) => void;
  onRename?: (entry: HistoryEntry, title: string) => void;
  onDelete?: (entry: HistoryEntry) => void;
  onCopy?: (entry: HistoryEntry) => void;
  now?: Date | number;
  locale?: string;
  loading?: boolean;
  /** Show the search field. Default true. */
  searchable?: boolean;
  query?: string;
  defaultQuery?: string;
  onQueryChange?: (query: string) => void;
  /** Accessible name. Default "History". */
  label?: string;
  /** Shown when there is no history at all. */
  emptyText?: ReactNode;
  className?: string;
}

export function HistoryList({
  entries,
  activeId,
  onSelect,
  onRename,
  onDelete,
  onCopy,
  now,
  locale,
  loading = false,
  searchable = true,
  query: queryProp,
  defaultQuery = '',
  onQueryChange,
  label = 'History',
  emptyText,
  className,
}: HistoryListProps) {
  const [query, setQuery] = useControllableState({ value: queryProp, defaultValue: defaultQuery, onChange: onQueryChange });
  const searchRef = useRef<HTMLInputElement | null>(null);
  const listRef = useRef<HTMLDivElement | null>(null);
  const lastFocused = useRef<string | null>(null);
  const headingBase = useId();

  const q = query.trim();
  const matches = useMemo(() => {
    const out = new Map<string, readonly number[]>();
    if (!q) return out;
    const needle = q.toLowerCase();
    for (const entry of entries) {
      const m = fuzzyMatch(q, entry.title);
      if (m) out.set(entry.id, m.indices);
      else if (entry.preview?.toLowerCase().includes(needle)) out.set(entry.id, []);
    }
    return out;
  }, [entries, q]);
  const visible = q ? entries.filter((e) => matches.has(e.id)) : entries;
  const groups = useMemo(() => groupHistoryByDay(visible, { now, locale }), [visible, now, locale]);
  const timeFormat = useMemo(() => new Intl.DateTimeFormat(locale, { hour: 'numeric', minute: '2-digit' }), [locale]);

  const rows = () => Array.from(listRef.current?.querySelectorAll<HTMLElement>(ROW) ?? []);

  // Exactly one row (and its buttons) is tabbable: the last focused, else the current entry, else the first.
  const syncTabStops = useCallback(() => {
    const all = rows();
    const stop = all.find((r) => r.dataset.historyId === lastFocused.current) ?? all.find((r) => r.getAttribute('aria-current') === 'true') ?? all[0];
    for (const row of all) {
      const on = row === stop;
      row.tabIndex = on ? 0 : -1;
      row.parentElement?.querySelectorAll<HTMLElement>('[data-history-action]').forEach((b) => {
        b.tabIndex = on ? 0 : -1;
      });
    }
  }, []);

  useLayoutEffect(() => {
    syncTabStops();
    const node = listRef.current;
    if (!node) return;
    const observer = new MutationObserver(syncTabStops);
    observer.observe(node, { childList: true, subtree: true, attributeFilter: ['aria-current'] });
    return () => observer.disconnect();
  }, [syncTabStops, loading]);

  const onListKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const target = event.target as HTMLElement;
    if (event.key === '/' && searchable && !target.matches('input, textarea')) {
      event.preventDefault();
      searchRef.current?.focus();
      return;
    }
    if (!target.matches(ROW)) return;
    const all = rows();
    const index = all.indexOf(target);
    let next: HTMLElement | undefined;
    if (event.key === 'ArrowDown') next = all[index + 1];
    else if (event.key === 'ArrowUp') next = all[index - 1];
    else if (event.key === 'Home') next = all[0];
    else if (event.key === 'End') next = all[all.length - 1];
    else return;
    event.preventDefault();
    next?.focus();
    next?.scrollIntoView({ block: 'nearest' });
  };

  const count = visible.length;
  return (
    <div className={cn('flex min-w-0 flex-col gap-3', className)}>
      {searchable && (
        <div className="flex flex-col gap-1">
          <Input
            ref={searchRef}
            type="search"
            aria-label={`Search ${label.toLowerCase()}`}
            placeholder="Search by title or words you said"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === 'Escape' && query) {
                event.preventDefault();
                setQuery('');
              } else if (event.key === 'ArrowDown') {
                event.preventDefault();
                rows()[0]?.focus();
              }
            }}
            leading={<PixelIcon name="search" />}
            trailing={query ? undefined : <span className="font-pixel text-px-1 text-ink-faint">/</span>}
          />
          <span aria-live="polite" className="min-h-4 font-pixel text-px-1 text-ink-faint">
            {q ? `${count} ${count === 1 ? 'match' : 'matches'}` : ''}
          </span>
        </div>
      )}

      {loading ? (
        <HistoryListSkeleton />
      ) : entries.length === 0 ? (
        <div className="flex flex-col gap-1 px-2 py-6">
          <p className="font-pixel text-px-1 text-ink">Nothing here yet</p>
          <p className="text-[13px] leading-5 text-ink-muted">{emptyText ?? 'Hold fn and start talking. What you say lands here, on this Mac only.'}</p>
        </div>
      ) : count === 0 ? (
        <p className="px-2 py-6 text-[14px] leading-5 text-ink-muted">Nothing matches "{q}". Try fewer letters.</p>
      ) : (
        <div
          ref={listRef}
          role="group"
          aria-label={label}
          className="flex flex-col gap-4"
          onFocus={(event) => {
            const row = (event.target as HTMLElement).closest<HTMLElement>(ROW);
            if (row?.dataset.historyId) {
              lastFocused.current = row.dataset.historyId;
              syncTabStops();
            }
          }}
          onKeyDown={onListKeyDown}
        >
          {groups.map((group, g) => (
            <section key={group.id} aria-labelledby={`${headingBase}${g}`} className="flex flex-col">
              <h3 id={`${headingBase}${g}`} className="flex h-7 items-center px-2 font-pixel text-px-1 text-ink-faint">
                {group.label}
              </h3>
              <ul className="flex flex-col gap-px">
                {group.entries.map((entry) => (
                  <HistoryRow
                    key={entry.id}
                    entry={entry}
                    active={entry.id === activeId}
                    indices={matches.get(entry.id)}
                    time={timeFormat.format(new Date(toTime(entry.updatedAt)))}
                    onSelect={onSelect ? () => onSelect(entry) : undefined}
                    onRename={onRename ? (title) => onRename(entry, title) : undefined}
                    onDelete={onDelete ? () => onDelete(entry) : undefined}
                    onCopy={onCopy ? () => onCopy(entry) : undefined}
                  />
                ))}
              </ul>
            </section>
          ))}
        </div>
      )}
    </div>
  );
}

export default HistoryList;
