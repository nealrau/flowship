/*
 * What the notch knows, from the app's own events and nothing else: the
 * dictation popup's state, Flow speaking, Flow working (and in which app, and
 * on what), Ghost mode waiting, another agent driving Flow, and the chat: what
 * the person asked, what Flow said back, and the steps of the task; the
 * question on top of the approval queue (Tab allows it, Esc denies it) and,
 * for a moment, how the person answered it; a question Flow asks the person
 * mid-task, with choices A to D (src-tauri agent/ask.rs). The chat
 * is the existing Agent conversation (the plan's reply and the task's events),
 * shown here; the notch sends nothing of its own except the person's request
 * and notes, through the same paths as the Agent screen and Tell Flow.
 *
 * `reduce` is pure, for the tests; the page keeps the result in a store.
 */
import type { AgentPlan, AgentTaskEvent, AgentVisual, AgentWorking, BubbleState, ContinuationCard, SpeechState } from '@/bridge/types';
import type { ApprovalAnswered, ApprovalCard, GhostApp, GhostWait } from '@/bridge/areas/ghost';
import { converseIdle, type ConverseState, type NotchHint } from '@/bridge/areas/converse';
import type { WebSource } from '@/bridge/areas/abilities';
import type { HearState } from '@/bridge/areas/hear';
import type { AskCard } from '@/bridge/areas/ask';
import type { NotchNotice } from '@/bridge/areas/restricted';
import { indicatorText } from '@/components/ghost-indicator';
import { FLOW } from '@/routes/main/agent/flow';
import { flowActionKind, type FlowActionKind } from '@ui/icons/flow-actions';
import type { NotchSignals } from './machine';
import type { NotchActivity } from './geometry';
import type { VoiceKind } from '../voice-mode';

/** How many lines the chat keeps. */
export const CHAT_KEEP = 40;

export type ChatEntry =
  | { kind: 'you'; key: string; text: string }
  /** `streaming`: Flow is still writing this paragraph; its text grows in place under the same key. */
  | { kind: 'flow'; key: string; text: string; streaming?: boolean }
  | { kind: 'step'; key: string; text: string; status: 'running' | 'done' | 'failed' | 'denied' }
  | { kind: 'ask'; key: string; text: string }
  /** The task's end; `sources`: the web pages its answer rests on, shown under it. */
  | { kind: 'done'; key: string; text: string; ok: boolean; sources?: WebSource[] };

/** One of Flow's tasks, as the notch lists it. */
export interface NotchTask {
  planId: string;
  /** What the person asked, short. */
  title: string;
  status: 'running' | 'waiting' | 'done' | 'failed' | 'stopped';
  /** Steps done and in all, when the plan has a list of steps (a screen task does not). */
  done: number;
  total: number;
  /** What Flow last said it is doing, in its own words. */
  words?: string;
  /** The action of the step `words` names, for its icon beside the line; unset once Flow says something else. */
  action?: FlowActionKind;
}

/** How a task ended, shown on the card for a moment (machine.ts RESULT_MS). */
export interface NotchResult {
  planId: string;
  title: string;
  text: string;
  ok: boolean;
  /** When it ended, in milliseconds since 1970. */
  at: number;
}

/** How many recent tasks the panel lists. */
export const TASKS_KEEP = 4;

/** How long "Allowed" or "Denied" stays on the card after the person answers a question. */
export const ANSWERED_MS = 1400;
/** A task's goal as Flow set it from the request, with the work style and which checks are met. */
export interface NotchGoal {
  outcome: string;
  doneWhen: string[];
  style: string[];
  met: boolean[];
}

export interface NotchFeed {
  bubble: BubbleState;
  /** What the person's voice is for while they talk: dictating, Flow, or editing (components/voice-mode.tsx). */
  voice: VoiceKind;
  speaking: boolean;
  /** What Flow is saying, while it says it. */
  spoken?: string;
  work: AgentWorking & { rogue?: boolean };
  /** The latest picture of Flow (or another agent) acting. */
  visual: { active: boolean; label?: string; client?: string };
  /** The last thing Flow said it was doing during this task, kept between actions. */
  label?: string;
  /** Another agent driving Flow right now. */
  client?: string;
  app: GhostApp;
  wait: GhostWait;
  /** The plan the chat follows: the one asked last, or running now. */
  planId: string | null;
  chat: ChatEntry[];
  /** A request typed here and not yet seen as a plan: its words, so the plan's own request is not shown twice. */
  echo: string | null;
  /** Running and recent tasks, newest first. */
  tasks: NotchTask[];
  /** The last task's end, while it shows. */
  result: NotchResult | null;
  /** Flow listening to the person during a task, and pausing for them (src-tauri converse.rs). */
  converse: ConverseState;
  /** Flow listening to the Mac's own sound right now (the `hear` tool, src-tauri agent/hear.rs). */
  hearing: boolean;
  /** A short line for a moment ("Press Esc again to stop"), and until when (milliseconds since 1970). */
  hint: { text: string; until: number } | null;
  /** How many drawings Flow has on the screen (the panel offers Clear while there are any). */
  drawings: number;
  /** The web pages each task's answer rests on, by plan. */
  sources: Record<string, WebSource[]>;
  /** The question on top of the approval queue (its top card), and how many wait in all. */
  question: ApprovalCard | null;
  waiting: number;
  /** How the person last answered a question, until when (milliseconds since 1970). */
  answered: { text: 'Allowed' | 'Denied'; title: string; until: number } | null;
  /** A question Flow asks the person mid-task (choices A to D), or null. */
  ask: AskCard | null;
  /** Each recent task's goal, by plan. */
  goals: Record<string, NotchGoal>;
  /** A task the Kill Switch ended, waiting at this launch to be continued or discarded. */
  continuation: ContinuationCard | null;
  /** A short line from the app, also while Flow is idle ("Stopped everything."), and until when (milliseconds since 1970). */
  notice: (Omit<NotchNotice, 'ms'> & { until: number }) | null;
  seq: number;
}

export const emptyFeed: NotchFeed = {
  bubble: 'hidden',
  voice: 'dictation',
  speaking: false,
  work: { active: false, mode: 'watch', since: 0 },
  visual: { active: false },
  app: {},
  wait: { active: false },
  planId: null,
  chat: [],
  echo: null,
  tasks: [],
  result: null,
  converse: converseIdle,
  hearing: false,
  hint: null,
  drawings: 0,
  sources: {},
  question: null,
  waiting: 0,
  answered: null,
  ask: null,
  goals: {},
  continuation: null,
  notice: null,
  seq: 0,
};

/** `at`: when the app sent it, in milliseconds since 1970 (the page stamps it). */
export type FeedEvent = (
  | { type: 'bubble'; state: BubbleState; kind?: VoiceKind }
  | { type: 'speech'; speech: SpeechState }
  | { type: 'working'; work: AgentWorking & { rogue?: boolean } }
  | { type: 'visual'; visual: AgentVisual & GhostApp }
  | { type: 'wait'; wait: GhostWait }
  | { type: 'wake'; plan: AgentPlan }
  | { type: 'plan'; plan: AgentPlan }
  | { type: 'task'; event: AgentTaskEvent }
  /** The person typed a request or a note here. */
  | { type: 'asked'; text: string; note: boolean }
  | { type: 'converse'; state: ConverseState }
  | { type: 'hear'; state: HearState }
  | { type: 'hint'; hint: NotchHint }
  /** Flow's drawings changed: how many are on screen now. */
  | { type: 'drawings'; count: number }
  /** What waits in the approval queue, oldest (the top card) first. */
  | { type: 'approvals'; cards: ApprovalCard[] }
  /** The person answered a question (a click, Tab or Esc). */
  | { type: 'answered'; answered: ApprovalAnswered }
  /** A task the Kill Switch ended waits to be continued (null: continued, discarded, or none). */
  | { type: 'continuation'; card: ContinuationCard | null }
  /** A short line from the app (null: put away). */
  | { type: 'notice'; notice: NotchNotice | null }
  /** The question Flow asks the person now, or null once answered. */
  | { type: 'ask'; card: AskCard | null }
) & { at?: number };

const trim = (chat: ChatEntry[]) => (chat.length > CHAT_KEEP ? chat.slice(chat.length - CHAT_KEEP) : chat);

/** Puts an entry in by its key: a newer version of a line replaces it in place. */
function put(chat: ChatEntry[], entry: ChatEntry): ChatEntry[] {
  const at = chat.findIndex((e) => e.key === entry.key);
  if (at < 0) return trim([...chat, entry]);
  const next = chat.slice();
  next[at] = entry;
  return next;
}

const same = (a: string, b: string) => a.trim().toLowerCase() === b.trim().toLowerCase();

/**
 * What Flow says about a plan changes as it goes (the plan, a question, the
 * outcome). Each new thing it says is a new line, after what came before; the
 * same words again are the same line.
 */
function said(chat: ChatEntry[], planId: string, text: string): ChatEntry[] {
  const words = text.trim();
  if (!words) return chat;
  const mine = chat.filter((e) => e.kind === 'flow' && e.key.startsWith(`reply-${planId}-`));
  if (mine.some((e) => same(e.text, words))) return chat;
  return put(chat, { kind: 'flow', key: `reply-${planId}-${words.length}-${words.slice(0, 32)}`, text: words });
}

/** A task title from the person's words: one line, at most 48 characters, a capital first. */
export function taskTitle(request: string): string {
  const one = request.replace(/\s+/g, ' ').trim();
  const cut = one.length > 48 ? `${one.slice(0, 47).replace(/\s+\S*$/, '')}...` : one;
  return cut ? cut[0]!.toUpperCase() + cut.slice(1) : `${FLOW}'s task`;
}

/** Updates one task in the list (adding it first when new), newest first, keeping the last few. */
function withTask(tasks: NotchTask[], planId: string, change: (t: NotchTask) => NotchTask, title?: string): NotchTask[] {
  const at = tasks.findIndex((t) => t.planId === planId);
  const base: NotchTask = at >= 0 ? tasks[at]! : { planId, title: title ?? `${FLOW}'s task`, status: 'running', done: 0, total: 0 };
  const next = change(title && at < 0 ? { ...base, title } : base);
  const rest = tasks.filter((t) => t.planId !== planId);
  return (at >= 0 ? [...tasks.slice(0, at), next, ...tasks.slice(at + 1)] : [next, ...rest]).slice(0, TASKS_KEEP);
}

const ended = (t: NotchTask) => t.status === 'done' || t.status === 'failed' || t.status === 'stopped';

/** The task's end: its own words when it said them, else a plain line. */
function resultOf(task: NotchTask | undefined, planId: string, text: string | undefined, ok: boolean, at: number): NotchResult {
  const words = text?.trim() || (ok ? 'Done.' : 'Stopped.');
  return { planId, title: task?.title ?? `${FLOW}'s task`, text: words, ok, at };
}

export function reduce(feed: NotchFeed, event: FeedEvent): NotchFeed {
  const next = reduceChat(feed, event);
  return next === feed ? feed : reduceTasks(feed, next, event);
}

/** The tasks and the result, from the same events. */
function reduceTasks(before: NotchFeed, feed: NotchFeed, event: FeedEvent): NotchFeed {
  const at = event.at ?? Date.now();
  switch (event.type) {
    case 'wake': {
      const plan = event.plan;
      if (!plan.steps.length) return feed;
      return { ...feed, tasks: withTask(feed.tasks, plan.id, (t) => ({ ...t, status: 'running', total: plan.steps.filter((s) => s.tool !== 'screen.task').length }), taskTitle(plan.request)), result: null };
    }
    case 'working': {
      const id = event.work.planId;
      if (!id) return feed;
      if (event.work.active) return { ...feed, tasks: withTask(feed.tasks, id, (t) => (ended(t) ? { ...t, status: 'running' } : t)), result: null };
      // The task ended. A 'done' event may already have said how; else it stopped.
      const task = feed.tasks.find((t) => t.planId === id);
      if (task && ended(task)) return feed;
      const tasks = withTask(feed.tasks, id, (t) => ({ ...t, status: 'stopped' }));
      return { ...feed, tasks, result: before.work.active ? resultOf(tasks.find((t) => t.planId === id), id, undefined, false, at) : feed.result };
    }
    case 'plan': {
      const plan = event.plan;
      if (plan.id.startsWith('mcp-') || !feed.tasks.some((t) => t.planId === plan.id)) return feed;
      const steps = plan.steps.filter((s) => s.tool !== 'screen.task');
      const done = steps.filter((s) => s.status === 'done' || s.status === 'skipped' || s.status === 'failed').length;
      const waiting = plan.steps.some((s) => s.status === 'waiting-approval');
      let tasks = withTask(feed.tasks, plan.id, (t) => ({ ...t, done, total: steps.length, status: ended(t) ? t.status : waiting ? 'waiting' : 'running', words: plan.reply?.trim() || t.words }));
      // A plan whose steps are all over, with no screen task to say so: it ended.
      if (steps.length && done === steps.length && !plan.steps.some((s) => s.tool === 'screen.task')) {
        const failed = steps.some((s) => s.status === 'failed');
        const task = tasks.find((t) => t.planId === plan.id);
        if (task && !ended(task)) {
          tasks = withTask(tasks, plan.id, (t) => ({ ...t, status: failed ? 'failed' : 'done' }));
          return { ...feed, tasks, result: resultOf(task, plan.id, plan.reply, !failed, at) };
        }
      }
      return { ...feed, tasks };
    }
    case 'task': {
      const e = event.event;
      switch (e.kind) {
        case 'say':
        case 'typing':
          return { ...feed, tasks: withTask(feed.tasks, e.planId, (t) => ({ ...t, words: e.text, action: undefined })) };
        case 'step':
          return {
            ...feed,
            tasks: withTask(feed.tasks, e.planId, (t) =>
              e.status === 'running' ? { ...t, words: e.title, action: flowActionKind(e.action) ?? undefined } : e.status === 'failed' && t.words === e.title ? { ...t, action: 'failed' } : t,
            ),
          };
        case 'ask':
          return { ...feed, tasks: withTask(feed.tasks, e.planId, (t) => ({ ...t, status: 'waiting', words: `Waiting for your OK: ${e.title}`, action: undefined })) };
        case 'done': {
          const tasks = withTask(feed.tasks, e.planId, (t) => ({ ...t, status: e.ok ? 'done' : 'failed' }));
          return { ...feed, tasks, result: resultOf(tasks.find((t) => t.planId === e.planId), e.planId, e.text, e.ok, at) };
        }
        default:
          return feed;
      }
    }
    default:
      return feed;
  }
}

function reduceChat(feed: NotchFeed, event: FeedEvent): NotchFeed {
  const seq = feed.seq + 1;
  switch (event.type) {
    case 'bubble': {
      const voice = event.kind ?? 'dictation';
      return feed.bubble === event.state && feed.voice === voice ? feed : { ...feed, bubble: event.state, voice, seq };
    }
    case 'speech': {
      const speaking = event.speech.state === 'speaking';
      const spoken = speaking ? event.speech.text : undefined;
      return feed.speaking === speaking && feed.spoken === spoken ? feed : { ...feed, speaking, spoken, seq };
    }
    case 'working': {
      const work = event.work;
      if (work.active) return { ...feed, work, planId: work.planId ?? feed.planId, seq };
      // The task ended: what it was doing and waiting for goes with it.
      return { ...feed, work, label: undefined, app: {}, wait: { active: false }, seq };
    }
    case 'visual': {
      const v = event.visual;
      const client = v.client?.trim() || undefined;
      const label = v.active && v.label?.trim() ? v.label.trim() : feed.label;
      const app = v.active && v.app ? { app: v.app, appId: v.appId } : feed.app;
      // Another agent's picture ends when it stops acting; Flow's own label lasts the task.
      return { ...feed, visual: { active: v.active, label: v.label, client }, client: v.active ? client : undefined, label: v.active || feed.work.active ? label : undefined, app, seq };
    }
    case 'wait':
      return { ...feed, wait: event.wait, seq };
    case 'wake': {
      const plan = event.plan;
      let chat = feed.chat;
      // A request said aloud shows as the person's line; one typed here is already there.
      const typed = feed.echo !== null;
      const last = [...chat].reverse().find((e) => e.kind === 'you');
      if (!typed && plan.request.trim() && !(last && same(last.text, plan.request))) chat = put(chat, { kind: 'you', key: `you-${plan.id}`, text: plan.request.trim() });
      if (plan.reply) chat = said(chat, plan.id, plan.reply);
      return { ...feed, planId: plan.id, chat, echo: null, seq };
    }
    case 'plan': {
      const plan = event.plan;
      // Another agent's questions ("mcp-" plans) are answered in the approval queue, not here.
      if (plan.id.startsWith('mcp-') || plan.id !== feed.planId) return feed;
      let chat = plan.reply ? said(feed.chat, plan.id, plan.reply) : feed.chat;
      for (const step of plan.steps) {
        // A screen task's own steps come as task events; a plan's steps show as they run.
        if (step.tool === 'screen.task' || step.status === 'pending') continue;
        const status = step.status === 'running' || step.status === 'waiting-approval' ? 'running' : step.status === 'done' ? 'done' : step.status === 'skipped' ? 'denied' : 'failed';
        chat = put(chat, { kind: 'step', key: `pstep-${plan.id}-${step.id}`, text: step.title, status });
      }
      return chat === feed.chat ? feed : { ...feed, chat, seq };
    }
    case 'task': {
      const e = event.event;
      let chat = feed.chat;
      // The paragraph Flow is writing: one entry, its text growing in place, streaming until its whole text comes.
      const writing = chat.find((entry): entry is Extract<ChatEntry, { kind: 'flow' }> => entry.kind === 'flow' && Boolean(entry.streaming) && entry.key.startsWith(`stream-${e.planId}-`));
      switch (e.kind) {
        case 'typing':
          chat = put(chat, { kind: 'flow', key: writing?.key ?? `stream-${e.planId}-${seq}`, text: e.text, streaming: true });
          break;
        case 'say':
          chat = put(chat, { kind: 'flow', key: writing?.key ?? `say-${e.planId}-${seq}`, text: e.text });
          break;
        case 'step':
          chat = put(chat, { kind: 'step', key: `step-${e.planId}-${e.id}`, text: e.title, status: e.status });
          break;
        case 'ask':
          chat = put(chat, { kind: 'ask', key: `ask-${e.requestId}`, text: `Waiting for your OK: ${e.title}` });
          break;
        case 'note': {
          const last = chat[chat.length - 1];
          if (!(last && last.kind === 'you' && same(last.text, e.text))) chat = put(chat, { kind: 'you', key: `note-${e.planId}-${seq}`, text: e.text });
          break;
        }
        case 'done': {
          const sources = feed.sources[e.planId];
          chat = put(chat, { kind: 'done', key: `done-${e.planId}`, text: e.text, ok: e.ok, ...(sources?.length ? { sources } : {}) });
          break;
        }
        case 'goal': {
          // The last few tasks' goals only.
          const kept = Object.entries(feed.goals).filter(([id]) => id !== e.planId).slice(-3);
          const goals = { ...Object.fromEntries(kept), [e.planId]: { outcome: e.outcome, doneWhen: e.doneWhen, style: e.style, met: e.met } };
          return { ...feed, goals, planId: feed.planId ?? e.planId, seq };
        }
        case 'sources': {
          // They come just before the end; one that came after still goes under it.
          // The last few tasks' sources only.
          const kept = Object.entries(feed.sources).filter(([id]) => id !== e.planId).slice(-7);
          const sources = { ...Object.fromEntries(kept), [e.planId]: e.sources.slice(0, 5) };
          const ended = chat.find((c) => c.key === `done-${e.planId}`);
          if (ended?.kind === 'done') chat = put(chat, { ...ended, sources: sources[e.planId] });
          return { ...feed, chat, sources, seq };
        }
      }
      // A step or the end: whatever was still being written is over.
      if (writing && e.kind !== 'typing' && e.kind !== 'say') chat = put(chat, { ...writing, streaming: false });
      return { ...feed, chat, planId: feed.planId ?? e.planId, seq };
    }
    case 'converse':
      return { ...feed, converse: event.state, seq };
    case 'hear':
      return { ...feed, hearing: event.state.on, seq };
    case 'hint':
      return { ...feed, hint: { text: event.hint.text, until: (event.at ?? Date.now()) + event.hint.ms }, seq };
    case 'drawings':
      return feed.drawings === event.count ? feed : { ...feed, drawings: event.count, seq };
    case 'approvals':
      return { ...feed, question: event.cards[0] ?? null, waiting: event.cards.length, seq };
    case 'answered':
      return { ...feed, answered: { text: event.answered.answer === 'allowed' ? 'Allowed' : 'Denied', title: event.answered.title, until: (event.at ?? Date.now()) + ANSWERED_MS }, seq };
    case 'continuation':
      return { ...feed, continuation: event.card, seq };
    case 'notice': {
      const n = event.notice;
      return { ...feed, notice: n ? { text: n.text, action: n.action, pane: n.pane, until: (event.at ?? Date.now()) + n.ms } : null, seq };
    }
    case 'ask':
      return { ...feed, ask: event.card, seq };
    case 'asked': {
      const text = event.text.trim();
      if (!text) return feed;
      return { ...feed, chat: put(feed.chat, { kind: 'you', key: `asked-${seq}`, text }), echo: event.note ? feed.echo : text, seq };
    }
  }
}

/** "2 of 3 checks", the work style, in one short line for the card; null when there is nothing to say. */
export function goalLine(goal: NotchGoal | undefined): string | null {
  if (!goal) return null;
  const parts: string[] = [];
  if (goal.doneWhen.length) parts.push(`${goal.met.filter(Boolean).length} of ${goal.doneWhen.length} checks`);
  parts.push(...goal.style);
  return parts.length ? parts.join(' \u00b7 ') : null;
}

/** The hint, while it shows at `now`. */
export function hintAt(feed: NotchFeed, now: number): string | null {
  return feed.hint && now < feed.hint.until ? feed.hint.text : null;
}

/** The app's line, while it shows at `now`. */
export function noticeAt(feed: NotchFeed, now: number): NotchFeed['notice'] {
  return feed.notice && now < feed.notice.until ? feed.notice : null;
}

/** Why Flow waits for the person, in a line, or null. */
export function pausedLine(feed: NotchFeed): string | null {
  if (!feed.converse.on && !feed.converse.paused) return null;
  if (feed.converse.paused === 'input') return "Paused: you're using the Mac";
  if (feed.converse.paused === 'voice') return `Paused: ${FLOW} waits until you say go on`;
  return null;
}

/** What the card's line says while Flow listens to the Mac's own sound. */
export const HEARING_LINE = 'Listening to the Mac';

/** What the card's line says first: a hint, then a pause, then Flow listening to the Mac, then the person's own words, else null (Flow's words). */
export function cardLine(feed: NotchFeed, now: number): string | null {
  const hint = hintAt(feed, now);
  if (hint) return hint;
  const paused = pausedLine(feed);
  if (paused) return paused;
  if (feed.hearing) return HEARING_LINE;
  if (feed.converse.heard) return `You: ${feed.converse.heard}`;
  return null;
}

/** The three signals the activity is read from. A question waiting for the person keeps the card up, as work does. */
export function signalsOf(feed: NotchFeed): NotchSignals {
  return { bubble: feed.bubble, speaking: feed.speaking, working: feed.work.active || Boolean(feed.client) || feed.wait.active || feed.question !== null || feed.ask !== null };
}

/** "Allowed" or "Denied" while it shows at `now`. */
export function answeredAt(feed: NotchFeed, now: number): { text: 'Allowed' | 'Denied'; title: string } | null {
  return feed.answered && now < feed.answered.until ? { text: feed.answered.text, title: feed.answered.title } : null;
}

/** Flow's own task (not another agent's): Tell Flow and Stop act on it. */
export function ownWork(feed: NotchFeed): boolean {
  return feed.work.active && !feed.client;
}

/** The short line on what Flow is doing, under the camera. */
export function workLine(feed: NotchFeed): string {
  if (feed.wait.active && feed.wait.app) return `Waiting for you to leave ${feed.wait.app}`;
  if (feed.client) return feed.visual.label?.trim() ? `${feed.client}: ${stripClient(feed.client, feed.visual.label)}` : `${feed.client} is using ${FLOW}`;
  if (feed.label) return feed.label;
  if (feed.work.mode === 'ghost') return feed.app.app ? `Working in ${feed.app.app}` : `${FLOW} is working`;
  return `${FLOW} is working`;
}

/** The longer sentence in the open panel. */
export function workSentence(feed: NotchFeed): string {
  if (feed.wait.active) return indicatorText({ app: feed.app.app, waitingFor: feed.wait.app ?? null });
  if (feed.client) return feed.visual.label?.trim() ? `${feed.client} is using ${FLOW}: ${stripClient(feed.client, feed.visual.label)}.` : `${feed.client} is using ${FLOW}.`;
  if (feed.work.mode === 'ghost') return indicatorText({ app: feed.app.app });
  return feed.label ? `${FLOW} is working: ${feed.label}.` : `${FLOW} is working.`;
}

/** A client's label arrives as "Claude Code is using Flow: Pressing Export"; the line shows what it is doing. */
function stripClient(client: string, label: string): string {
  const prefix = `${client} is using ${FLOW}:`;
  const text = label.trim();
  return text.toLowerCase().startsWith(prefix.toLowerCase()) ? text.slice(prefix.length).trim() || text : text;
}

/**
 * The pointer companion follows the notch (src-tauri companion.rs): on screen
 * while Flow listens, works or speaks; its bubble carries what Flow is saying.
 * When a task ends it leaves with the overlay at once: only the notch keeps
 * the result card for its RESULT_MS. Pointing at the notch alone does not
 * bring it.
 */
export function companionOf(activity: NotchActivity, feed: NotchFeed): { shown: boolean; line: string | null } {
  const shown = activity !== 'idle';
  const line = feed.speaking && feed.spoken ? feed.spoken : null;
  return { shown, line: shown ? line : null };
}

/**
 * The activity the companion follows: the notch's settled one (a quick hand-over
 * keeps it), except that the end of a task is at once, not held for SETTLE_MS.
 */
export function companionActivity(raw: NotchActivity, settled: NotchActivity): NotchActivity {
  return raw === 'idle' && settled === 'working' ? 'idle' : settled;
}
