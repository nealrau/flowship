/*
 * The bridge for Ghost mode, its indicator and the approval queue (ideas 3 and 4). Owner: builder-ghost.
 * One file per area (docs/flow-upgrade/contracts.md): its settings (mirroring
 * src-tauri/src/settings/ghost.rs, camelCase JSON, same defaults), the events
 * it sends to the webviews, its commands, and both implementations of them.
 */
import { invoke } from '@tauri-apps/api/core';

// eslint-disable-next-line @typescript-eslint/no-empty-object-type
export interface GhostSettings {}

export const ghostDefaults: GhostSettings = {};

/* ------------------------------------------------------ approval queue */

/** What the user can answer. */
export type ApprovalChoice = 'allow' | 'deny' | 'allowAll';

/** One request waiting in the approval queue (`Card` in src-tauri/src/approvals.rs). */
export interface ApprovalCard {
  id: string;
  /**
   * Who asks: Flow's own task, another agent through Flow MCP, Buddies, a cloud request with personal data, or
   * smart parsing ("intent": what was dictated may be a request for Flow; allow asks Flow, deny types it).
   */
  source: 'agent' | 'mcp' | 'buddies' | 'disclosure' | 'intent';
  /** The other agent's name, for "mcp". */
  client?: string;
  /** What Flow wants to do, one line. */
  title: string;
  /** Why, or exactly what will be sent or changed. */
  detail: string;
  /** The app the action touches. */
  app?: string;
  /** Requests one "Allow all" answers: one task, or one client. */
  scope: string;
  /** In the order offered. Allow and Deny always. */
  choices: ApprovalChoice[];
  /** When the wait runs out, in milliseconds since 1970; then it counts as a no. */
  expiresAt: number;
  /** True when Flow heard the request nearby and the person did not start it themselves. Left out otherwise. */
  heard?: boolean;
}

/* ------------------------------------------------------------ Ghost mode */

/**
 * The extra fields Ghost mode's indicator reads from 'agent-visual' and
 * 'agent-working' (src-tauri agent/types.rs): the app Flow is using, and
 * whether it waits for the user to leave that app.
 */
export interface GhostApp {
  /** The app's name, such as "Safari". */
  app?: string;
  /** Its bundle id (macOS) or executable (Windows), for its pixel icon. */
  appId?: string;
}

/** Flow waits to use the app the user is in (Ghost mode never types into it while the user works). */
export interface GhostWait {
  active: boolean;
  planId?: string;
  app?: string;
  appId?: string;
  /** When Flow gives up waiting and says so, in milliseconds since 1970. */
  until?: number;
}

/** Events this area sends to the webviews: name to payload. */
export interface GhostEvents {
  /** What waits in the approval queue changed. An empty list: nothing waits. */
  approvals: ApprovalCard[];
  /** Ghost mode waits for the app the user is in, or stopped waiting. */
  'ghost-wait': GhostWait;
}

/** Commands of this area, as `bridge.ghost`. */
export interface GhostBridge {
  /** What waits in the approval queue, oldest first. */
  approvals(): Promise<ApprovalCard[]>;
  /** The user's answer. Returns how many requests it settled (Allow all can settle several). */
  answer(id: string, choice: ApprovalChoice): Promise<number>;
  /** The queue page's height after layout, so its window fits the cards. */
  fit(height: number): Promise<void>;
  /** "Use it now" on the indicator: Flow may use the app the user is in, for this run only. True when that run was waiting. */
  useAppNow(planId: string): Promise<boolean>;
}

/** Native: each method calls a Tauri command (snake_case) in src-tauri. */
export const call = <T>(cmd: string, args?: Record<string, unknown>) => invoke<T>(cmd, args);
export const ghostTauri: GhostBridge = {
  approvals: () => call('approvals_list'),
  answer: (id, choice) => call('approvals_answer', { id, choice }),
  fit: (height) => call('approvals_fit', { height }),
  useAppNow: (planId) => call('ghost_use_app_now', { planId }),
};

/** The preview's sample requests, so the queue page shows something in a plain browser. */
export function sampleApprovals(now = Date.now()): ApprovalCard[] {
  return [
    {
      id: 'demo-1',
      source: 'agent',
      title: 'Press "Send" in Mail',
      detail: 'Sending reaches other people and cannot be unsent.',
      app: 'Mail',
      scope: 'task:demo',
      choices: ['allow', 'deny', 'allowAll'],
      expiresAt: now + 5 * 60_000,
    },
    {
      id: 'demo-2',
      source: 'mcp',
      client: 'Claude Code',
      title: 'Press "Export" in Keynote',
      detail: 'Flow cannot tell everything this does, so it checks with you first.',
      scope: 'mcp:Claude Code',
      choices: ['allow', 'deny', 'allowAll'],
      expiresAt: now + 2 * 60_000,
    },
    {
      id: 'demo-3',
      source: 'agent',
      title: 'Press "Buy now" in Safari',
      detail: 'Spending money always waits for your OK.',
      app: 'Safari',
      scope: 'task:demo',
      choices: ['allow', 'deny'],
      expiresAt: now + 5 * 60_000,
    },
  ];
}

/** Applies an answer to a list the way the queue does (core `Queue::answer`): returns what is left and how many it settled. */
export function applyAnswer(cards: readonly ApprovalCard[], id: string, choice: ApprovalChoice): { left: ApprovalCard[]; settled: number } {
  const card = cards.find((c) => c.id === id);
  if (!card) return { left: [...cards], settled: 0 };
  const all = choice === 'allowAll' && card.choices.includes('allowAll');
  const gone = (c: ApprovalCard) => c.id === id || (all && c.scope === card.scope && c.choices.includes('allowAll'));
  const left = cards.filter((c) => !gone(c));
  return { left, settled: cards.length - left.length };
}

/** Browser preview: answers from memory, so every screen works in a plain browser. */
/** How the mock sends this area's events (one signature per event, so the shared emit fits). */
export interface GhostEmit {
  (event: 'approvals', payload: ApprovalCard[]): void;
  (event: 'ghost-wait', payload: GhostWait): void;
}

export function ghostMock(emit: GhostEmit): GhostBridge {
  let cards = sampleApprovals();
  return {
    approvals: async () => cards,
    answer: async (id, choice) => {
      const { left, settled } = applyAnswer(cards, id, choice);
      if (!settled) throw new Error('That request is no longer waiting.');
      cards = left;
      emit('approvals', cards);
      return settled;
    },
    fit: async () => {},
    useAppNow: async (planId) => {
      emit('ghost-wait', { active: false, planId });
      return true;
    },
  };
}
