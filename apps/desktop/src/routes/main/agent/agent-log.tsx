/*
 * What Flow did, newest first, from the native action log, with Undo on every
 * entry the executor can reverse. A page at a time, sized to the window, with
 * search and a status filter at the top that go back to the first page.
 */
import { useMemo, useRef, useState } from 'react';
import type { ActionLogEntry, PlanStep } from '@/bridge/types';
import { ActionLog, type ActionLogItem } from '@ui/components/action-log';
import { Button } from '@ui/components/button';
import { Input, Select, type SelectOption } from '@ui/components/input';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { Pager, useFitCount, usePaging } from '../pages';
import { FLOW } from './flow';

/** The place a tool acts in, for the log's app column and filter. */
function placeOf(tool: string | undefined): string | undefined {
  if (!tool) return undefined;
  if (tool === 'open.url') return 'Browser';
  if (tool === 'open.settings' || tool.startsWith('settings.')) return 'System Settings';
  if (tool === 'open.app' || tool === 'open.folder' || tool.startsWith('files.')) return 'Finder';
  if (tool.startsWith('music.')) return 'Music';
  if (tool === 'note.add') return 'Notes';
  if (tool === 'reminder.add') return 'Reminders';
  if (tool.startsWith('system.') || tool === 'volume.set') return 'macOS';
  if (tool.startsWith('knowledge.') || tool === 'text.write' || tool === 'answer.compute') return FLOW;
  if (tool.startsWith('handoff.')) return 'You';
  return undefined;
}

type Lookup<T> = (planId: string, stepId: string) => T;

function toItem(entry: ActionLogEntry, toolOf: Lookup<string | undefined>, verdictOf: Lookup<PlanStep['verdict']>): ActionLogItem {
  const at = new Date(entry.at);
  const timestamp = Number.isNaN(at.getTime()) ? '' : at.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });
  // Another agent's action (D72) carries that agent's name, so the log says who asked.
  const app = entry.client ?? placeOf(toolOf(entry.planId, entry.stepId));
  const by = entry.client ? `${entry.client} asked for this through ${FLOW}.` : undefined;
  switch (entry.outcome) {
    case 'denied':
      // A hard limit, not a no from the user (D69).
      if (verdictOf(entry.planId, entry.stepId) === 'block')
        return { id: entry.id, title: entry.description, detail: 'A hard limit stopped this step, so it did not run.', timestamp, app, status: 'undone', icon: <PixelIcon name="lock" /> };
      // The log component has no "denied" status: show it as not having happened, with a cross and the reason.
      return { id: entry.id, title: entry.description, detail: 'You said no, so this did not happen.', timestamp, app, status: 'undone', icon: <PixelIcon name="close" /> };
    case 'failed':
      return { id: entry.id, title: entry.description, detail: by, timestamp, app, status: 'failed' };
    case 'undone':
      return { id: entry.id, title: entry.description, detail: by, timestamp, app, status: 'undone', undoable: false };
    default:
      return { id: entry.id, title: entry.description, detail: by, timestamp, app, status: 'done', undoable: entry.undoable };
  }
}

const STATUS_FILTER: SelectOption[] = [
  { value: 'all', label: 'Any status' },
  { value: 'done', label: 'Done' },
  { value: 'undone', label: 'Undone or not run' },
  { value: 'failed', label: 'Failed' },
];

export function AgentLog({
  log,
  toolOf,
  verdictOf,
  undoing,
  onUndo,
}: {
  log: ActionLogEntry[];
  toolOf: Lookup<string | undefined>;
  verdictOf: Lookup<PlanStep['verdict']>;
  undoing: string[];
  onUndo: (entryId: string) => void;
}) {
  const items = useMemo(() => log.map((entry) => toItem(entry, toolOf, verdictOf)), [log, toolOf, verdictOf]);
  const [search, setSearch] = useState('');
  const [status, setStatus] = useState('all');
  const needle = search.trim().toLowerCase();
  const visible = useMemo(
    () =>
      items.filter(
        (item) =>
          (status === 'all' || item.status === status) &&
          (!needle || [item.title, item.detail, item.app].filter(Boolean).join(' ').toLowerCase().includes(needle)),
      ),
    [items, status, needle],
  );
  const listRef = useRef<HTMLDivElement | null>(null);
  // An entry with a detail line and its Undo row is about 96 px; plan for that so a page never overflows.
  const perPage = useFitCount(listRef, { row: 96, reserve: 24 + 44, rows: 'li' });
  const paging = usePaging(visible, perPage, `${needle}|${status}`);
  const last = items.find((i) => i.undoable && i.status === 'done');

  if (items.length === 0) return <p className="text-[14px] leading-6 text-ink-muted">Nothing yet. Every action {FLOW} takes on your Mac shows here.</p>;

  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center gap-2">
        <Input
          type="search"
          aria-label="Search actions"
          placeholder="Search actions"
          value={search}
          onChange={(event) => setSearch(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === 'Escape' && search) {
              event.preventDefault();
              setSearch('');
            }
          }}
          leading={<PixelIcon name="search" />}
          wrapperClassName="min-w-40 flex-1"
        />
        <Select aria-label="Status" options={STATUS_FILTER} value={status} onValueChange={setStatus} className="w-44" />
        <Button size="sm" icon={<PixelIcon name="undo" />} disabled={!last} loading={Boolean(last && undoing.includes(last.id))} onClick={() => last && onUndo(last.id)}>
          Undo last
        </Button>
      </div>
      <div ref={listRef}>
        {visible.length === 0 ? (
          <p className="py-2 text-[14px] leading-5 text-ink-muted">No actions match.</p>
        ) : (
          <ActionLog title={`What ${FLOW} did, newest first`} items={paging.items} filters={false} pending={undoing} onUndo={(item) => onUndo(item.id)} />
        )}
      </div>
      <Pager page={paging.page} pageCount={paging.pageCount} onPage={paging.setPage} label="Activity" />
    </div>
  );
}
