/*
 * ActionLog: what the Agent did, newest first, with undo.
 *
 * Adapted from "Audit Log" by corr on 21st.dev
 * (https://21st.dev/@corr/components/audit-log). Kept: the item model (title,
 * description, timestamp, actor, type, status, icon); a timeline with a
 * connector running between the item markers; filters built from the values
 * actually present (actor, type, status) plus a text search across every
 * field; the "nothing matches these filters" empty state; per-item actions.
 * Changed for FlowShip: the actor becomes the app the Agent touched; the
 * Radix context menu (Open record, Review change, Copy ID) becomes a visible
 * Undo or Redo button per reversible action, plus an optional Undo last in
 * the header; statuses are done, running, waiting for you, failed and undone,
 * each with a pixel icon and a word, failed on mark and undone struck
 * through, so nothing relies on color; lucide icons, pill tags and rounded
 * borders become pixel icons, small stepped frames and a dotted connector;
 * the filter bar uses FlowShip's Input and Select.
 */
import { useId, useMemo, useState, type ReactNode } from 'react';
import { cn } from './cn';
import { PixelIcon } from '../icons/PixelIcon';
import { Button } from './button';
import { Input, Select, type SelectOption } from './input';
import { FrameLayer, PixelGlyph, PixelSpinner, dottedColumn } from './pixel';

export type ActionStatus = 'done' | 'running' | 'waiting' | 'failed' | 'undone';

export interface ActionLogItem {
  id: string;
  title: string;
  detail?: string;
  /** Display time, such as "2:14 PM" or "2m ago". */
  timestamp: string;
  /** The app or place the Agent acted in: Calendar, Mail, Finder. */
  app?: string;
  status: ActionStatus;
  /** The action can be reversed. */
  undoable?: boolean;
  /** Replaces the status glyph in the marker. */
  icon?: ReactNode;
}

const STATUS_WORD: Record<ActionStatus, string> = {
  done: 'done',
  running: 'running',
  waiting: 'waiting for you',
  failed: 'failed',
  undone: 'undone',
};

function StatusMarker({ status, icon }: { status: ActionStatus; icon?: ReactNode }) {
  return (
    <span
      aria-hidden
      className={cn(
        'relative isolate z-[1] grid size-6 shrink-0 place-items-center',
        status === 'failed' ? 'text-on-mark' : status === 'undone' ? 'text-ink-faint' : 'text-ink',
      )}
    >
      <FrameLayer
        className={cn(
          status === 'failed' && '[--frame-fill:var(--mark)]',
          status === 'undone' && '[--frame-fill:var(--paper-sunken)] [--frame-color:var(--ink-faint)]',
          status === 'waiting' && '[--frame-fill:var(--paper-sunken)]',
        )}
      />
      {status === 'running' ? (
        <PixelSpinner />
      ) : (
        (icon ?? (status === 'failed' ? <PixelGlyph name="bang" /> : <PixelIcon name={status === 'done' ? 'check' : status === 'waiting' ? 'help' : 'undo'} />))
      )}
    </span>
  );
}

function Tag({ children, strong }: { children: ReactNode; strong?: boolean }) {
  return (
    <span className={cn('relative isolate inline-flex h-5 items-center px-1 font-pixel text-px-1', strong ? 'text-on-mark' : 'text-ink-muted')}>
      <FrameLayer className={strong ? '[--frame-fill:var(--mark)]' : '[--frame-fill:var(--paper)] [--frame-color:var(--rule)]'} />
      {children}
    </span>
  );
}

export interface ActionLogProps {
  items: readonly ActionLogItem[];
  onUndo?: (item: ActionLogItem) => void;
  onRedo?: (item: ActionLogItem) => void;
  /** Adds "Undo last" to the header for the newest undoable action. */
  onUndoLast?: (item: ActionLogItem) => void;
  /** Show search and filters. Default true. */
  filters?: boolean;
  /** Item ids whose undo is in flight. */
  pending?: readonly string[];
  title?: string;
  className?: string;
}

export function ActionLog({ items, onUndo, onRedo, onUndoLast, filters = true, pending = [], title = 'Actions', className }: ActionLogProps) {
  const [search, setSearch] = useState('');
  const [app, setApp] = useState<string>('all');
  const [status, setStatus] = useState<string>('all');
  const headingId = useId();

  const apps = useMemo<SelectOption[]>(
    () => [{ value: 'all', label: 'All apps' }, ...Array.from(new Set(items.map((i) => i.app).filter((a): a is string => Boolean(a)))).sort().map((a) => ({ value: a, label: a }))],
    [items],
  );
  const statuses = useMemo<SelectOption[]>(
    () => [{ value: 'all', label: 'Any status' }, ...Array.from(new Set(items.map((i) => i.status))).map((s) => ({ value: s, label: STATUS_WORD[s] }))],
    [items],
  );

  const needle = search.trim().toLowerCase();
  const visible = items.filter(
    (item) =>
      (app === 'all' || item.app === app) &&
      (status === 'all' || item.status === status) &&
      (!needle || [item.title, item.detail, item.app, STATUS_WORD[item.status]].filter(Boolean).join(' ').toLowerCase().includes(needle)),
  );
  const last = items.find((i) => i.undoable && i.status === 'done');

  return (
    <section aria-labelledby={headingId} className={cn('flex min-w-0 flex-col gap-3', className)}>
      <div className="flex items-center justify-between gap-3">
        <h3 id={headingId} className="font-pixel text-px-1 text-ink">
          {title}
        </h3>
        {onUndoLast && (
          <Button size="sm" icon={<PixelIcon name="undo" />} disabled={!last} onClick={() => last && onUndoLast(last)} aria-keyshortcuts="Meta+Z">
            Undo last
          </Button>
        )}
      </div>

      {filters && (
        <div className="grid grid-cols-[minmax(0,1fr)_auto_auto] gap-2">
          <Input type="search" aria-label="Search actions" placeholder="Search actions" value={search} onChange={(e) => setSearch(e.target.value)} leading={<PixelIcon name="search" />} />
          <Select aria-label="App" options={apps} value={app} onValueChange={setApp} className="w-32" />
          <Select aria-label="Status" options={statuses} value={status} onValueChange={setStatus} className="w-36" />
        </div>
      )}

      {visible.length === 0 ? (
        <p className="px-1 py-6 text-[14px] leading-5 text-ink-muted">{items.length === 0 ? 'The Agent has not done anything yet.' : 'No actions match these filters.'}</p>
      ) : (
        <ol className="flex flex-col">
          {visible.map((item, index) => {
            const busy = pending.includes(item.id);
            const canUndo = item.undoable && item.status === 'done' && onUndo;
            const canRedo = item.undoable && item.status === 'undone' && onRedo;
            return (
              <li key={item.id} className="relative flex gap-3 pb-4 last:pb-0">
                {index < visible.length - 1 && (
                  <span aria-hidden className="absolute top-7 bottom-1 left-[11px] block w-0.5 bg-ink-faint" style={dottedColumn(2, 2, 2)} />
                )}
                <StatusMarker status={item.status} icon={item.icon} />
                <div className="flex min-w-0 flex-1 flex-col gap-1 pt-0.5">
                  <div className="flex items-start justify-between gap-3">
                    <p className={cn('min-w-0 text-[14px] leading-5', item.status === 'undone' ? 'text-ink-muted line-through decoration-1' : 'text-ink')}>{item.title}</p>
                    <span className="shrink-0 font-pixel text-px-1 text-ink-faint">{item.timestamp}</span>
                  </div>
                  {item.detail && <p className="text-[13px] leading-5 text-ink-muted">{item.detail}</p>}
                  <div className="flex flex-wrap items-center gap-2 pt-1">
                    {item.app && <span className="font-pixel text-px-1 text-ink">{item.app}</span>}
                    <Tag strong={item.status === 'failed'}>{STATUS_WORD[item.status]}</Tag>
                    <span className="flex-1" />
                    {canUndo && (
                      <Button size="sm" icon={<PixelIcon name="undo" />} loading={busy} onClick={() => onUndo?.(item)} aria-label={`Undo: ${item.title}`}>
                        Undo
                      </Button>
                    )}
                    {canRedo && (
                      <Button size="sm" variant="ghost" loading={busy} onClick={() => onRedo?.(item)} aria-label={`Redo: ${item.title}`}>
                        Redo
                      </Button>
                    )}
                  </div>
                </div>
              </li>
            );
          })}
        </ol>
      )}
    </section>
  );
}

export default ActionLog;
