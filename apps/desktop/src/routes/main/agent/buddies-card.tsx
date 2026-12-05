/*
 * Flow Buddies on the Agent screen (idea 7): when Flow asks for Buddies, the
 * card says in plain words that the task will use the user's usage faster,
 * with the estimate; while they work, each Buddy's part and how it went; at
 * the end, the task's total usage (Flow's and every Buddy's). Events come
 * from 'flow-buddies' and are kept per plan, like the task feed.
 */
import { bridge } from '@/bridge';
import type { BuddyEvent, BuddyUsage } from '@/bridge/areas/buddies';
import { PixelSpinner } from '@ui/components/pixel';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { FLOW } from './flow';
import { createStore, useStore } from './store';

export interface BuddiesState {
  phase: 'asking' | 'declined' | 'working';
  count: number;
  atOnce?: number;
  faster: number;
  total: number;
  ceiling: number;
  measured: boolean;
  buddies: { index: number; part: string; status: 'waiting' | 'working' | 'done' | 'failed' | 'stopped'; text?: string }[];
  usage?: BuddyUsage;
}

/** "3", "1.6". */
function times(n: number): string {
  return Math.abs(n - Math.round(n)) < 0.05 ? String(Math.round(n)) : n.toFixed(1);
}

/** The plain words about usage, the same as the approval request says. */
export function usageWords(faster: number, total: number, ceiling: number, measured: boolean): string {
  const basis = measured ? 'an estimate from this task so far' : 'a rough estimate, since the task had just started';
  const sum = total < 1.05 ? 'about the same number of tokens as working alone' : `about ${times(total)} times as many tokens as working alone`;
  return `While they work, this task uses your usage about ${times(faster)} times faster. In total it should use ${sum} (${basis}). Buddies stop on their own after about ${ceiling.toLocaleString('en-US')} tokens.`;
}

export function totalWords(usage: BuddyUsage): string {
  const cached = usage.cacheReadTokens ? ` (${usage.cacheReadTokens.toLocaleString('en-US')} from the cache, which costs much less)` : '';
  return `This task used ${usage.inputTokens.toLocaleString('en-US')} tokens in${cached} and ${usage.outputTokens.toLocaleString('en-US')} out, with every Buddy counted.`;
}

/** Folds one event into a plan's state. */
export function reduce(state: BuddiesState | undefined, event: BuddyEvent): BuddiesState | undefined {
  switch (event.kind) {
    case 'asking':
      return { phase: 'asking', count: event.count, faster: event.faster, total: event.total, ceiling: event.ceiling, measured: event.measured, buddies: [] };
    case 'declined':
      return state ? { ...state, phase: 'declined' } : undefined;
    case 'started':
      return {
        phase: 'working',
        count: event.count,
        atOnce: event.atOnce,
        faster: event.faster,
        total: event.total,
        ceiling: event.ceiling,
        measured: event.measured,
        buddies: state?.buddies ?? [],
      };
    case 'buddy': {
      if (!state) return state;
      const rest = state.buddies.filter((b) => b.index !== event.index);
      const next = { index: event.index, part: event.part, status: event.status, ...(event.text ? { text: event.text } : {}) };
      return { ...state, buddies: [...rest, next].sort((a, b) => a.index - b.index) };
    }
    case 'usage':
      return state ? { ...state, usage: event.usage } : state;
  }
}

const store = createStore<Record<string, BuddiesState>>({});

bridge.on('flow-buddies', (event) => {
  store.set((all) => {
    const next = reduce(all[event.planId], event);
    return next ? { ...all, [event.planId]: next } : all;
  });
});

const STATUS: Record<BuddiesState['buddies'][number]['status'], string> = {
  waiting: 'waiting for a turn',
  working: 'working',
  done: 'done',
  failed: 'could not finish',
  stopped: 'stopped',
};

export function BuddiesView({ state }: { state: BuddiesState }) {
  const heading =
    state.phase === 'asking'
      ? `${FLOW} wants to call ${state.count} Buddies`
      : state.phase === 'declined'
        ? `${FLOW} works alone`
        : `${state.count} Buddies are helping`;
  return (
    <section aria-label="Buddies" className="flex flex-col gap-2 border-2 border-ink bg-paper px-3 py-2">
      <p className="flex items-center gap-2 font-pixel text-px-1 text-ink">
        <PixelIcon name={state.phase === 'declined' ? 'info' : 'warning'} className="shrink-0" />
        {heading}
      </p>
      {state.phase === 'declined' ? (
        <p className="text-[14px] leading-5 text-ink-muted">Buddies did not start, so {FLOW} does the task alone, at the usual pace.</p>
      ) : (
        <p className="text-[14px] leading-5 text-ink">
          Buddies are helpers that do parts of the task at the same time. {usageWords(state.faster, state.total, state.ceiling, state.measured)}
          {state.phase === 'asking' && ' Answer in the approval list at the right of the screen.'}
        </p>
      )}
      {state.buddies.length > 0 && (
        <ol className="flex flex-col gap-1">
          {state.buddies.map((b) => (
            <li key={b.index} className="flex items-start gap-2 text-[14px] leading-5 text-ink-muted">
              <span className="mt-[1px] shrink-0">
                {b.status === 'working' ? <PixelSpinner /> : b.status === 'done' ? <PixelIcon name="check" className="text-moss" /> : <PixelIcon name={b.status === 'waiting' ? 'info' : 'warning'} />}
              </span>
              <span className="min-w-0">
                Buddy {b.index + 1}: {b.part}, {STATUS[b.status]}
                {b.text && b.status !== 'working' && <span className="block text-[13px]">{b.text}</span>}
              </span>
            </li>
          ))}
        </ol>
      )}
      {state.usage && <p className="text-[13px] leading-5 text-ink-muted">{totalWords(state.usage)}</p>}
    </section>
  );
}

/** The Buddies card for one task, when Flow has asked for Buddies. */
export function BuddiesCard({ planId }: { planId: string }) {
  const state = useStore(store)[planId];
  return state ? <BuddiesView state={state} /> : null;
}
