/*
 * What Flow did, newest first, from the native action log, with Undo on every
 * entry the executor can reverse.
 */
import type { ActionLogEntry, PlanStep } from '@/bridge/types';
import { ActionLog, type ActionLogItem } from '@ui/components/action-log';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { FLOW } from './flow';
import { Panel } from './panel';

/** The place a tool acts in, for the log's app column and filter. */
function placeOf(tool: string | undefined): string | undefined {
  if (!tool) return undefined;
  if (tool === 'open.url') return 'Browser';
  if (tool === 'open.settings' || tool.startsWith('settings.')) return 'System Settings';
  if (tool === 'open.app' || tool === 'open.folder' || tool.startsWith('files.')) return 'Finder';
  if (tool.startsWith('system.')) return 'macOS';
  if (tool.startsWith('knowledge.')) return FLOW;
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
  const items = log.map((entry) => toItem(entry, toolOf, verdictOf));
  const reversible = items.some((i) => i.undoable);

  return (
    <Panel className="flex flex-col gap-3 p-5">
      <ActionLog
        title={`What ${FLOW} did`}
        items={items}
        filters={items.length > 5}
        pending={undoing}
        onUndo={(item) => onUndo(item.id)}
        onUndoLast={reversible ? (item) => onUndo(item.id) : undefined}
      />
      <p className="text-[13px] leading-5 text-ink-muted">
        {items.length === 0
          ? `Everything ${FLOW} does on your Mac is listed here, newest first.`
          : reversible
            ? 'Undo appears on every action that can be reversed.'
            : `No action here can be undone from ${FLOW}.`}
      </p>
    </Panel>
  );
}
