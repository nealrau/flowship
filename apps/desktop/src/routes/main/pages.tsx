/*
 * Pages instead of scrolling. PageTabs switches between a view's pages (or a
 * Settings section's pages) from the top of the content; every page has its
 * own route, so Back, Forward, links and the command menu land on it. Pager
 * turns a list that can grow into pages of a fixed size, with Previous, Next
 * and "Page 2 of 5", so a list never scrolls the window. Search and filters
 * reset it to the first page.
 */
import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type ReactNode, type RefObject } from 'react';
import { cn } from '@ui/components/cn';
import { FrameLayer } from '@ui/components/pixel';
import { SegmentedControl } from '@ui/components/segmented-control';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { useMain } from './context';
import type { PageInfo, SettingsSection, View } from './routes';

/* ------------------------------------------------------------ page tabs */

/** Ids that tie a page tab to its panel. */
export function pageTabIds(base: string, page: string): { tab: string; panel: string } {
  return { tab: `${base}-tab-${page}`, panel: `${base}-panel-${page}` };
}

export interface PageTabsProps {
  view: View;
  section?: SettingsSection;
  pages: readonly PageInfo[];
  current: string;
  /** Names the tab list: "Home pages", "Agent settings pages". */
  label: string;
  /** Base for the tab and panel ids (pageTabIds). */
  idBase: string;
  /** Settings uses the small size, so a section's pages fit one row at the window's default width. */
  size?: 'sm' | 'md';
  className?: string;
}

/**
 * The page switcher at the top of the content: the indented segmented control
 * as tabs. Arrow keys move between pages and keep focus on the tabs (the tabs
 * pattern); the page itself changes route.
 */
export function PageTabs({ view, section, pages, current, label, idBase, size = 'md', className }: PageTabsProps) {
  const { go } = useMain();
  return (
    <SegmentedControl<string>
      kind="tabs"
      size={size}
      aria-label={label}
      value={current}
      onValueChange={(page) => go(view, { section, page })}
      className={cn('max-w-full flex-wrap gap-y-1 self-start', className)}
      options={pages.map((p) => ({
        value: p.id,
        // On a narrow window only the current page keeps its word; the others show their icon (the word stays for screen readers).
        label: p.icon && p.id !== current ? <span className="sr-only @lg:not-sr-only">{p.label}</span> : p.label,
        mark: p.icon ? <PixelIcon name={p.icon} /> : undefined,
        id: pageTabIds(idBase, p.id).tab,
        controls: pageTabIds(idBase, p.id).panel,
      }))}
    />
  );
}

/** The panel for the current page, labelled by its tab. */
export function PagePanel({ idBase, page, children, className }: { idBase: string; page: string; children: ReactNode; className?: string }) {
  const ids = pageTabIds(idBase, page);
  return (
    <div role="tabpanel" id={ids.panel} aria-labelledby={ids.tab} className={cn('flex min-h-0 flex-col', className)}>
      {children}
    </div>
  );
}

/* ---------------------------------------------------------------- pager */

export interface Paging<T> {
  page: number;
  pageCount: number;
  items: T[];
  setPage: (page: number) => void;
}

/**
 * Splits a list into pages of `perPage`. Changing `resetKey` (a search, a
 * filter) goes back to the first page; the page also stays inside the range
 * when items are removed.
 */
export function usePaging<T>(all: readonly T[], perPage: number, resetKey: unknown = null): Paging<T> {
  const [page, setPage] = useState(1);
  const pageCount = Math.max(1, Math.ceil(all.length / Math.max(1, perPage)));
  const first = useRef(true);
  useEffect(() => {
    if (first.current) {
      first.current = false;
      return;
    }
    setPage(1);
  }, [resetKey]);
  const current = Math.min(page, pageCount);
  const items = useMemo(() => all.slice((current - 1) * perPage, current * perPage), [all, current, perPage]);
  return { page: current, pageCount, items, setPage };
}

export interface FitOptions {
  /** The designed height of one row, in px. Larger text makes rows taller; the first row is measured. */
  row: number;
  /** Space kept below the list for the pager and the page's bottom padding, in px. */
  reserve?: number;
  /** Space between rows, in px. */
  gap?: number;
  min?: number;
  max?: number;
  /**
   * A selector for the rows, when they are not the list's own children (a list
   * drawn by another component). Without it the list's first child is the row.
   */
  rows?: string;
}

/**
 * How many rows fit between the top of a list and the bottom of the content
 * area, so one page of the list never makes the window scroll. Measured again
 * when the window, the text size, or anything above the list changes.
 */
export function useFitCount(listRef: RefObject<HTMLElement | null>, { row, reserve = 64, gap = 0, min = 1, max = 50, rows }: FitOptions): number {
  const [count, setCount] = useState(() => Math.max(min, Math.min(max, 6)));
  const options = useRef({ row, reserve, gap, min, max, rows });
  options.current = { row, reserve, gap, min, max, rows };
  const measure = useRef(() => {});
  measure.current = () => {
    const node = listRef.current;
    if (!node) return;
    const o = options.current;
    const area = document.getElementById('main-content');
    // One row, never the whole list: a list's height depends on the count, and measuring it
    // would make the count swing back and forth (the Activity page flickered between 1 and 5).
    const first = (o.rows ? node.querySelector(o.rows) : node.firstElementChild) as HTMLElement | null;
    const rowHeight = Math.max(o.row, first ? first.getBoundingClientRect().height : 0);
    const areaTop = area ? area.getBoundingClientRect().top : 0;
    const areaHeight = area ? area.clientHeight : window.innerHeight;
    const top = node.getBoundingClientRect().top - areaTop + (area?.scrollTop ?? 0);
    const fits = Math.floor((areaHeight - top - o.reserve + o.gap) / (rowHeight + o.gap));
    setCount(Math.max(o.min, Math.min(o.max, fits)));
  };

  // Attach to the list whenever it appears (it may mount after the first render), and follow the
  // window, the text size, and anything above the list that changes height.
  const attached = useRef<HTMLElement | null>(null);
  const detach = useRef<(() => void) | null>(null);
  useLayoutEffect(() => {
    const node = listRef.current;
    if (node === attached.current) return;
    detach.current?.();
    detach.current = null;
    attached.current = node;
    if (!node) return;
    const run = () => measure.current();
    run();
    const observer = new ResizeObserver(run);
    const area = document.getElementById('main-content');
    if (area) observer.observe(area);
    const page = node.closest('[data-page-root]');
    if (page) observer.observe(page);
    window.addEventListener('resize', run);
    detach.current = () => {
      observer.disconnect();
      window.removeEventListener('resize', run);
    };
  });
  useLayoutEffect(
    () => () => {
      detach.current?.();
      detach.current = null;
      attached.current = null;
    },
    [],
  );
  useLayoutEffect(() => measure.current(), [row, reserve, gap, min, max]);
  return count;
}

/**
 * The height left between an element's top and the bottom of the content
 * area, less `reserve`, for something that should fill the page (the Code
 * terminal). Never less than `min`; the page scrolls only when even that does
 * not fit.
 */
export function useRemainingHeight(ref: RefObject<HTMLElement | null>, reserve: number, min = 160): number {
  const [height, setHeight] = useState(min);
  useLayoutEffect(() => {
    const measure = () => {
      const node = ref.current;
      if (!node) return;
      const area = document.getElementById('main-content');
      const areaTop = area ? area.getBoundingClientRect().top : 0;
      const areaHeight = area ? area.clientHeight : window.innerHeight;
      const top = node.getBoundingClientRect().top - areaTop + (area?.scrollTop ?? 0);
      setHeight(Math.max(min, Math.floor(areaHeight - top - reserve)));
    };
    measure();
    const observer = new ResizeObserver(measure);
    const area = document.getElementById('main-content');
    if (area) observer.observe(area);
    const root = ref.current?.closest('[data-page-root]');
    if (root) observer.observe(root);
    window.addEventListener('resize', measure);
    return () => {
      observer.disconnect();
      window.removeEventListener('resize', measure);
    };
  }, [ref, reserve, min]);
  return height;
}

export interface MeasuredPages {
  page: number;
  pageCount: number;
  /** The current page's rows: all.slice(start, end). */
  start: number;
  end: number;
  setPage: (page: number) => void;
}

/**
 * Pages for a list whose rows differ in height. Every row is rendered once
 * more in a hidden copy of the list (`measureRef`, same width), measured, and
 * taken in order until the next row would not fit above the bottom of the
 * content area. `reserve` keeps room below the list (the pager, padding).
 */
export function useMeasuredPages(
  count: number,
  { listRef, measureRef, reserve, resetKey = null, version = null }: { listRef: RefObject<HTMLElement | null>; measureRef: RefObject<HTMLElement | null>; reserve: number; resetKey?: unknown; version?: unknown },
): MeasuredPages {
  const [starts, setStarts] = useState<number[]>([0]);
  const [page, setPage] = useState(1);
  const measure = useRef(() => {});
  measure.current = () => {
    const list = listRef.current;
    const copy = measureRef.current;
    if (!list || !copy) return;
    const area = document.getElementById('main-content');
    const areaTop = area ? area.getBoundingClientRect().top : 0;
    const areaHeight = area ? area.clientHeight : window.innerHeight;
    const top = list.getBoundingClientRect().top - areaTop + (area?.scrollTop ?? 0);
    const available = Math.max(0, areaHeight - top - reserve);
    const heights = Array.from(copy.children, (child) => child.getBoundingClientRect().height);
    const next = [0];
    let used = 0;
    heights.forEach((h, i) => {
      if (used > 0 && used + h > available) {
        next.push(i);
        used = 0;
      }
      used += h;
    });
    setStarts((before) => (before.length === next.length && before.every((v, i) => v === next[i]) ? before : next));
  };
  useLayoutEffect(() => measure.current(), [count, version, reserve]);
  useLayoutEffect(() => {
    const run = () => measure.current();
    const observer = new ResizeObserver(run);
    const area = document.getElementById('main-content');
    if (area) observer.observe(area);
    if (measureRef.current) observer.observe(measureRef.current);
    const root = listRef.current?.closest('[data-page-root]');
    if (root) observer.observe(root);
    window.addEventListener('resize', run);
    return () => {
      observer.disconnect();
      window.removeEventListener('resize', run);
    };
  }, [listRef, measureRef]);
  const first = useRef(true);
  useEffect(() => {
    if (first.current) {
      first.current = false;
      return;
    }
    setPage(1);
  }, [resetKey]);
  const pageCount = Math.max(1, starts.length);
  const current = Math.min(page, pageCount);
  const start = starts[current - 1] ?? 0;
  const end = Math.min(count, starts[current] ?? count);
  return { page: current, pageCount, start, end, setPage };
}

export interface PagerProps {
  page: number;
  pageCount: number;
  onPage: (page: number) => void;
  /** What is being paged, for screen readers: "History", "Your words". */
  label: string;
  className?: string;
}

function PagerButton({ onClick, enabled, children, label }: { onClick: () => void; enabled: boolean; children: ReactNode; label: string }) {
  // aria-disabled, not disabled: the button keeps focus at the first or last page.
  return (
    <button
      type="button"
      aria-label={label}
      aria-disabled={!enabled || undefined}
      onClick={() => {
        if (enabled) onClick();
      }}
      className={cn(
        'group/pg relative isolate inline-flex h-7 cursor-pointer items-center gap-1.5 px-2 font-pixel text-px-1',
        enabled ? 'text-ink' : 'cursor-default text-ink-faint',
      )}
    >
      <FrameLayer className={enabled ? 'group-hover/pg:[--frame-fill:var(--paper-sunken)]' : '[--frame-color:var(--ink-faint)] [--frame-fill:var(--paper-sunken)]'} />
      {children}
    </button>
  );
}

/** Previous, "Page 2 of 5", Next. Hidden when everything fits on one page. */
export function Pager({ page, pageCount, onPage, label, className }: PagerProps) {
  const statusId = useId();
  if (pageCount <= 1) return null;
  return (
    <nav aria-label={`${label} pages`} className={cn('flex shrink-0 items-center gap-3', className)}>
      <PagerButton label="Previous page" enabled={page > 1} onClick={() => onPage(page - 1)}>
        <PixelIcon name="chevron-left" />
        Previous
      </PagerButton>
      <span id={statusId} aria-live="polite" className="font-pixel text-px-1 text-ink-muted">
        Page {page} of {pageCount}
      </span>
      <PagerButton label="Next page" enabled={page < pageCount} onClick={() => onPage(page + 1)}>
        Next
        <PixelIcon name="chevron-right" />
      </PagerButton>
    </nav>
  );
}

/* -------------------------------------------------------- settings page */

/**
 * One Settings section: its name as the page heading (h1), where the shown
 * page runs (RunsWhere) right after it, the page tabs when the section has
 * more than one page, then the page.
 */
export function SettingsPage({
  section,
  title,
  marker,
  description,
  tabs,
  children,
}: {
  section: SettingsSection;
  title: string;
  /** Right after the title: where the shown page runs (RunsWhere). */
  marker?: ReactNode;
  description?: ReactNode;
  tabs?: ReactNode;
  children: ReactNode;
}) {
  const id = `settings-${section}`;
  return (
    <section id={id} aria-labelledby={`${id}-title`} className="flex flex-col gap-4">
      <header className="flex flex-col gap-2">
        <div className="min-w-0">
          <h1 id={`${id}-title`} tabIndex={-1} className="inline font-display text-disp-2 text-ink">
            {title}
          </h1>
          {marker && <span className="ml-2 inline-block align-middle">{marker}</span>}
        </div>
        {description && <div className="max-w-[62ch] text-[14px] leading-6 text-ink-muted">{description}</div>}
      </header>
      {tabs}
      {children}
    </section>
  );
}

/**
 * One page of a Settings section, under the tabs: its name as a heading for
 * screen readers (the tab already shows it), a line on what it is for, then
 * the settings. `titleId` labels groups on the page (pageTitleId in routes.ts).
 */
export function SettingsPageBody({ titleId, title, description, children, className }: { titleId: string; title: string; description?: ReactNode; children: ReactNode; className?: string }) {
  return (
    <div className={cn('flex flex-col gap-4', className)}>
      <h2 id={titleId} className="sr-only">
        {title}
      </h2>
      {description && <div className="max-w-[62ch] text-[14px] leading-6 text-ink-muted">{description}</div>}
      {children}
    </div>
  );
}
