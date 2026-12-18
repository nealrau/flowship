/*
 * The bridge for Ghost mode, its indicator (the notch surface) and the approval queue (ideas 3 and 4). Owner: builder-ghost.
 * One file per area (docs/flow-upgrade/contracts.md): its settings (mirroring
 * src-tauri/src/settings/ghost.rs, camelCase JSON, same defaults), the events
 * it sends to the webviews, its commands, and both implementations of them.
 */
import { invoke } from '@tauri-apps/api/core';

export interface GhostSettings {
  /** Flow's mark beside the pointer while Flow listens, works or speaks, with its short lines. On by default. */
  companion: boolean;
  /** Taps on the trackpad when the pointer reaches or leaves the notch, Flow starts listening, and an answer shows. On by default. */
  haptics: boolean;
  /** Tab allows and Esc denies the request on top of the approval queue (src-tauri approvals.rs). On by default. */
  answerKeys: boolean;
}

export const ghostDefaults: GhostSettings = { companion: true, haptics: true, answerKeys: true };

/* ------------------------------------------------------ approval queue */

/** What the user can answer. */
export type ApprovalChoice = 'allow' | 'deny' | 'allowAll' | 'allowAlways';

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
  /**
   * On the top card while keyboard answers are on: "tab" (Tab allows, Esc denies) or "click" (a payment or an install:
   * allowing takes a click, Esc denies). Left out on every other card.
   */
  keys?: 'tab' | 'click';
}

/** The person answered a request, by a click or a key: the notch says so for a moment. */
export interface ApprovalAnswered {
  answer: 'allowed' | 'denied';
  title: string;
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

/* ------------------------------------------------------- the notch surface */

/** The camera housing of a built-in display, in points from the screen's left (`Notch` in src-tauri platform/mod.rs). */
export interface NotchBox {
  x: number;
  width: number;
  height: number;
}

/** The screen the notch surface sits on: the main display (`NotchScreen` in src-tauri platform/mod.rs). */
export interface NotchScreen {
  /** Its frame, in points from the main display's top-left. */
  x: number;
  y: number;
  width: number;
  height: number;
  /** The camera housing, measured from the screen; null on a display without one. */
  notch: NotchBox | null;
  /** The menu bar's height in points. */
  menuBar: number;
}

/** The states `flowship --notch <state>` puts on the notch, for screenshots (src-tauri notch.rs DEMO_STATES). */
export type NotchDemoState = 'idle' | 'listening' | 'speaking' | 'working' | 'open';

/** A state asked for from the command line. No state: the live one. `bubble`: the box drawn without a notch. */
export interface NotchDemo {
  state?: NotchDemoState;
  bubble: boolean;
}

/** What the notch page reads when it loads (`Surface` in src-tauri notch.rs). */
export interface NotchSurface {
  screen: NotchScreen;
  demo?: NotchDemo;
}

/** The notch's visible shape, in points from its screen's top-left, with its lower corners' radius: where the pointer counts as on it, and where its window takes clicks. */
export interface NotchRegion {
  x: number;
  y: number;
  width: number;
  height: number;
  radius: number;
}

/** One finished movement of the notch's shape (components/notch/motion.ts), for one log line. */
export interface NotchMotionReport {
  to: string;
  ms: number;
  frames: number;
  longestMs: number;
  retargets: number;
  heldBack: boolean;
}

/** One step of `flowship --fade-test` (src-tauri fade_test.rs): begin, enter or leave Agent mode for run `run`, end. */
export interface FadeTestPhase {
  phase: 'begin' | 'enter' | 'exit' | 'end';
  run?: number;
}

/** One fade's frame timing, from a page, for the fade test's table. `dir` 'rest': the page's frame interval before the runs. */
export interface FadeTestReport {
  window: string;
  run: number;
  dir: 'enter' | 'exit' | 'rest';
  durationMs: number;
  frames: number;
  intervalMs: number;
  worstMs: number;
  dropped: number;
}

/** `flowship --motion-test` (src-tauri motion_test.rs): begin or end, with the display's rate. */
export interface MotionTestPhase {
  phase: 'begin' | 'end';
  hz: number;
}

/** One glide of Flow's cursor as the overlay drew it, for the motion test's table. */
export interface MotionTestReport {
  target: [number, number];
  ended: [number, number];
  frames: number;
  worstMs: number;
  durationMs: number;
}

/** Events this area sends to the webviews: name to payload. */
export interface GhostEvents {
  /** `flowship --motion-test`: Flow's cursor glides on the overlay while each frame is timed. */
  'motion-test': MotionTestPhase;
  /** `flowship --fade-test N`: the Agent-mode fade, entered and left on the real overlays, its frames timed. */
  'fade-test': FadeTestPhase;
  /** What waits in the approval queue changed. An empty list: nothing waits. */
  approvals: ApprovalCard[];
  /** The person answered a request (a click, Tab or Esc). */
  'approval-answered': ApprovalAnswered;
  /** Ghost mode waits for the app the user is in, or stopped waiting. */
  'ghost-wait': GhostWait;
  /** The pointer is on the notch's visible shape (true) or off it (false): decided by the app from the pointer's position, never by page events. */
  'notch-hover': boolean;
  /** The notch window shows only the camera housing now (true, at idle) or all of its frame (false). */
  'notch-clip': boolean;
  /** The person went elsewhere (a mouse-down off the notch's visible shape, another app, another Space, the screen slept or locked): close the panel, the field too. The reason, for the log. */
  'notch-dismiss': string;
  /** The panel lost the keyboard (another window became key): the app already took it back; the field only lets go. The reason, for the log. */
  'notch-release': string;
  /** The notch's screen changed (a display was added, removed or rearranged), or its page has just loaded. */
  'notch-screen': NotchSurface;
  /** `flowship --notch <state>`: show this state until `--notch off`. */
  'notch-demo': NotchDemo;
  /** Flow's voice level while it speaks, 0 to 1: the one input the voice drives (src-tauri notch.rs voice_level). */
  'notch-voice': number;
  /** The pointer companion is on screen or not, and the bubble's line (src-tauri companion.rs). */
  companion: { shown: boolean; line?: string };
  /** The pointer moved, in points from the main display's top-left (only while the companion shows). */
  'companion-pointer': { x: number; y: number };
  /** Flow points at a place on the main display, with a short label: the companion flies there, rests, and comes back. */
  'companion-point': { x: number; y: number; width: number; height: number; label: string };
  /** A short line for the companion's bubble; it fades by itself. */
  'companion-say': { text: string };
}

/** Commands of this area, as `bridge.ghost`. */
export interface GhostBridge {
  /** What waits in the approval queue, oldest first. */
  approvals(): Promise<ApprovalCard[]>;
  /** The user's answer. Returns how many requests it settled (Allow all can settle several). */
  answer(id: string, choice: ApprovalChoice): Promise<number>;
  /** The queue page's height after layout, so its window fits the cards. */
  fit(height: number): Promise<void>;
  /** The queue page drew this request as its top card: Tab and Esc may answer it once their guard has passed. */
  seen(id: string): Promise<void>;
  /** "Use it now" on the indicator: Flow may use the app the user is in, for this run only. True when that run was waiting. */
  useAppNow(planId: string): Promise<boolean>;
  /** The notch surface's screen and demo state; null where there is no notch window (Windows until Step 10). */
  notchSurface(): Promise<NotchSurface | null>;
  /** The visible shape the page draws: where the pointer counts as on the notch, and the only place its window takes clicks. The window itself never moves. */
  notchRegion(shape: NotchRegion): Promise<void>;
  /** One finished movement of the shape: one log line with its time, frames, longest frame and the window's moves (none). */
  notchMotion(report: NotchMotionReport): Promise<void>;
  /** The person clicked into the notch's chat field (true) or is done with it: the panel takes the keyboard without bringing FlowShip forward, or gives it back. */
  notchTyping(on: boolean, why?: 'Esc' | 'sent' | 'closed'): Promise<boolean>;
  /** The panel is open (true) or closed: the app watches for a click away from the shape only while it is open or the field has the keyboard. */
  notchOpen(open: boolean): Promise<void>;
  /** A request typed in the notch's chat field: the same path as a request said in Agent mode. */
  notchAsk(text: string): Promise<void>;
  /** The notch page has painted: the app shows its window now. */
  notchReady(): Promise<void>;
  /** The page shows the idle shape, settled (true), or is about to draw anything else (false). Idle: the window may shrink to the camera housing, so video is never covered; anything else: the window is whole when this resolves. Resolves to whether the window is shrunk. */
  notchIdle(idle: boolean): Promise<boolean>;
  /** One line for the log: what the notch shows changed (open, card, wings, idle), so each change can be counted. */
  notchTrace(line: string): Promise<void>;
  /** The panel's Settings: FlowShip's settings window, pressed by the person. */
  notchSettings(): Promise<void>;
  /** What the notch shows, for the pointer companion: on screen or not, and the line for its bubble. */
  companionState(shown: boolean, line?: string | null): Promise<void>;
  /** What the companion shows now, for an overlay page that has just loaded. */
  companionNow(): Promise<{ shown: boolean; line?: string } | null>;
  /** One fade's frame timing during `flowship --fade-test`. */
  fadeTestReport(report: FadeTestReport): Promise<void>;
  /** One glide of Flow's cursor during `flowship --motion-test`. */
  motionTestReport(report: MotionTestReport): Promise<void>;
}

/** Native: each method calls a Tauri command (snake_case) in src-tauri. */
export const call = <T>(cmd: string, args?: Record<string, unknown>) => invoke<T>(cmd, args);
export const ghostTauri: GhostBridge = {
  approvals: () => call('approvals_list'),
  answer: (id, choice) => call('approvals_answer', { id, choice }),
  fit: (height) => call('approvals_fit', { height }),
  seen: (id) => call('approvals_seen', { id }),
  useAppNow: (planId) => call('ghost_use_app_now', { planId }),
  notchSurface: () => call('notch_surface'),
  notchRegion: (shape) => call('notch_region', { shape }),
  notchMotion: (report) => call('notch_motion', { report }),
  notchTyping: (on, why) => call('notch_typing', { on, why }),
  notchOpen: (open) => call('notch_open', { open }),
  notchAsk: (text) => call('notch_ask', { text }),
  notchReady: () => call('notch_ready'),
  notchIdle: (idle) => call('notch_idle', { idle }),
  notchTrace: (line) => call('notch_trace', { line }),
  notchSettings: () => call('notch_settings'),
  companionState: (shown, line) => call('companion_state', { shown, line: line ?? null }),
  companionNow: () => call('companion_now'),
  fadeTestReport: (report) => call('fade_test_report', { report }),
  motionTestReport: (report) => call('motion_test_report', { report }),
};

/** The owner's 14-inch MacBook Pro, measured: 1512 by 982 points, a notch 185 wide and 32 tall. The preview's screen. */
export const SAMPLE_NOTCH_SCREEN: NotchScreen = { x: 0, y: 0, width: 1512, height: 982, notch: { x: 663.5, width: 185, height: 32 }, menuBar: 32 };

/** The same size without a notch (an external display, or a Mac without one): menu bar 24. */
export const SAMPLE_PLAIN_SCREEN: NotchScreen = { x: 0, y: 0, width: 1512, height: 982, notch: null, menuBar: 24 };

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
      keys: 'tab',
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

/** The preview's stand-in for `Request::click_only`: a payment or an install. */
const clickOnly = (card: ApprovalCard) => /^(Spending money|Installing software)/.test(card.detail);

/** Only the top card says how the keyboard answers it, as the queue does (src-tauri `Approvals::cards`). */
export function withFrontKeys(cards: readonly ApprovalCard[], on = true): ApprovalCard[] {
  return cards.map((card, i) => {
    const { keys: _old, ...rest } = card;
    return i === 0 && on ? { ...rest, keys: clickOnly(card) ? 'click' : 'tab' } : rest;
  });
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
  (event: 'approval-answered', payload: ApprovalAnswered): void;
  (event: 'ghost-wait', payload: GhostWait): void;
}

/** `ask`: what the preview does with a request typed in the notch (the mock's own plan and run). */
export function ghostMock(emit: GhostEmit, ask: (text: string) => Promise<void> = async () => {}): GhostBridge {
  let cards = sampleApprovals();
  return {
    approvals: async () => cards,
    answer: async (id, choice) => {
      const card = cards.find((c) => c.id === id);
      const { left, settled } = applyAnswer(cards, id, choice);
      if (!settled) throw new Error('That request is no longer waiting.');
      cards = withFrontKeys(left);
      emit('approvals', cards);
      emit('approval-answered', { answer: choice === 'deny' ? 'denied' : 'allowed', title: card?.title ?? '' });
      return settled;
    },
    fit: async () => {},
    seen: async () => {},
    useAppNow: async (planId) => {
      emit('ghost-wait', { active: false, planId });
      return true;
    },
    // "?notch=plain" in the address previews the box drawn on a display without a notch.
    notchSurface: async () => ({ screen: typeof location !== 'undefined' && new URLSearchParams(location.search).get('notch') === 'plain' ? SAMPLE_PLAIN_SCREEN : SAMPLE_NOTCH_SCREEN }),
    notchRegion: async () => {},
    notchMotion: async () => {},
    notchTyping: async () => true,
    notchOpen: async () => {},
    notchReady: async () => {},
    notchIdle: async () => false,
    notchTrace: async () => {},
    notchSettings: async () => {},
    companionState: async () => {},
    companionNow: async () => null,
    fadeTestReport: async () => {},
    motionTestReport: async () => {},
    notchAsk: async (text) => {
      if (!text.trim()) throw new Error('Type what Flow should do.');
      await ask(text.trim());
    },
  };
}
