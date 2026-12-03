/*
 * Flow's plan-then-run loop over the bridge: ask for a plan, run it, follow
 * 'agent-plan' events live, answer approvals, and keep the action log fresh.
 * The state lives in a module store, so a plan keeps going (and keeps waiting
 * for your OK) while another screen is open.
 */
import { useEffect } from 'react';
import { bridge } from '@/bridge';
import type { ActionLogEntry, AgentPlan, PlanStep } from '@/bridge/types';
import { errorText } from './panel';
import { needsOk } from './risk';
import { createStore, useStore } from './store';

export type Answer = 'allowed' | 'denied';

/** Where the plan stands, read from its steps. */
export type PlanStage = 'ready' | 'running' | 'waiting' | 'paused' | 'finished' | 'empty';

const OVER = new Set<PlanStep['status']>(['done', 'skipped', 'failed']);

export function planStage(plan: AgentPlan, runInFlight: boolean): PlanStage {
  const { steps } = plan;
  if (steps.length === 0) return 'empty';
  if (steps.some((s) => s.status === 'waiting-approval')) return 'waiting';
  if (steps.some((s) => s.status === 'running')) return 'running';
  if (steps.every((s) => OVER.has(s.status))) return 'finished';
  if (runInFlight) return 'running';
  return steps.every((s) => s.status === 'pending') ? 'ready' : 'paused';
}

/** A step marked risky that the plan does not stop for. Flow refuses to run such a plan. */
export function unguardedStep(plan: AgentPlan): PlanStep | undefined {
  return plan.steps.find((s) => needsOk(s) && !s.needsApproval);
}

const copyPlan = (plan: AgentPlan): AgentPlan => ({ ...plan, steps: plan.steps.map((s) => ({ ...s })) });

interface AgentState {
  /** What is in the request field. */
  request: string;
  /** The request being planned or last planned. */
  asked: string;
  plan: AgentPlan | null;
  planning: boolean;
  runInFlight: boolean;
  answers: Record<string, Answer>;
  answering: string | null;
  error: string | null;
  log: ActionLogEntry[];
  undoing: string[];
  /** A Stop is on its way to the executor. */
  stopping: boolean;
  /** The user stopped this run; cleared by the next Run or request. */
  stopped: boolean;
}

const store = createStore<AgentState>({
  request: '',
  asked: '',
  plan: null,
  planning: false,
  runInFlight: false,
  answers: {},
  answering: null,
  error: null,
  log: [],
  undoing: [],
  stopping: false,
  stopped: false,
});

const patch = (next: Partial<AgentState>) => store.set((s) => ({ ...s, ...next }));

// Every step's tool and verdict, kept across plans, so the action log can name
// the place it acted in and tell a hard-limit block from a no.
const tools = new Map<string, string>();
const verdicts = new Map<string, PlanStep['verdict']>();
// The request being planned, so a plan event that beats the promise is adopted.
let askingFor: string | null = null;
let ticket = 0;

function setPlan(next: AgentPlan | null) {
  if (next)
    for (const step of next.steps) {
      tools.set(`${next.id}/${step.id}`, step.tool);
      if (step.verdict) verdicts.set(`${next.id}/${step.id}`, step.verdict);
    }
  patch({ plan: next });
}

function toolOf(planId: string, stepId: string): string | undefined {
  return tools.get(`${planId}/${stepId}`);
}

function verdictOf(planId: string, stepId: string): PlanStep['verdict'] {
  return verdicts.get(`${planId}/${stepId}`);
}

/** Tool ids seen in plans this session, for the always-ask list. */
function seenTools(): string[] {
  return Array.from(new Set(tools.values()));
}

/** Reads the action log again (after another agent's action settles, for example). */
export function refreshAgentLog(): void {
  refreshLog();
}

function refreshLog() {
  bridge.agent
    .log()
    .then((entries) => patch({ log: entries.map((e) => ({ ...e })) }))
    .catch(() => {});
}

const unlisten = bridge.on('agent-plan', (next) => {
  // Other agents' actions waiting for your OK ("mcp-" plans) are asked elsewhere (mcp-asks.tsx);
  // they never replace the plan on this screen, but their outcome lands in the log.
  if (next.id.startsWith('mcp-')) {
    refreshLog();
    return;
  }
  const shown = store.get().plan;
  const adopt = !shown && askingFor !== null && askingFor === next.request;
  if (!adopt && shown?.id !== next.id) return;
  setPlan(copyPlan(next));
  refreshLog();
});
import.meta.hot?.dispose(unlisten);

// A plan the wake word started while the user dictated (D85): it is shown here
// like one asked in the box, and runs while the native side runs it.
const unlistenWake = bridge.on('agent-wake', ({ plan, running }) => {
  ticket++;
  askingFor = null;
  patch({ asked: plan.request, answers: {}, error: null, planning: false, stopped: false, runInFlight: running });
  setPlan(copyPlan(plan));
});
const unlistenWorking = bridge.on('agent-working', (work) => {
  if (!work.active && work.planId && store.get().plan?.id === work.planId && store.get().runInFlight) {
    patch({ runInFlight: false });
    refreshLog();
  }
});
import.meta.hot?.dispose(() => {
  unlistenWake();
  unlistenWorking();
});

function setRequest(request: string) {
  patch({ request });
}

async function ask(request: string) {
  const text = request.trim();
  if (!text) return;
  const mine = ++ticket;
  askingFor = text;
  patch({ asked: text, plan: null, answers: {}, error: null, planning: true, stopped: false });
  try {
    const next = await bridge.agent.plan(text);
    if (mine === ticket) {
      setPlan(copyPlan(next));
      // A screen task starts at once: each action in it asks for your OK where your mode says so.
      if (next.steps.length === 1 && next.steps[0]?.tool === 'screen.task' && next.steps[0].status === 'pending') void run(next.id);
    }
  } catch (e) {
    if (mine === ticket) patch({ error: `${errorText(e)} Try asking in fewer words.` });
  } finally {
    if (mine === ticket) {
      askingFor = null;
      patch({ planning: false });
    }
  }
}

async function run(id: string) {
  patch({ error: null, runInFlight: true, stopped: false });
  try {
    const next = await bridge.agent.run(id);
    if (store.get().plan?.id === next.id) setPlan(copyPlan(next));
  } catch (e) {
    if (store.get().plan?.id === id) patch({ error: errorText(e) });
  } finally {
    patch({ runInFlight: false });
    refreshLog();
  }
}

async function answer(step: PlanStep, allow: boolean) {
  const shown = store.get().plan;
  if (!shown) return;
  const id = shown.id;
  patch({ answering: step.id, error: null });
  let carryOn = false;
  try {
    const updated = allow ? await bridge.agent.approve(id, step.id) : await bridge.agent.deny(id, step.id);
    const latest = store.get().plan;
    if (!latest || latest.id !== id) return;
    const steps = latest.steps.map((s) => (s.id === step.id ? { ...s, ...updated } : s));
    patch({ answers: { ...store.get().answers, [step.id]: allow ? 'allowed' : 'denied' } });
    setPlan({ ...latest, steps });
    refreshLog();
    // An OK lets the plan carry on. A no stops it; the rest can still be run on purpose.
    carryOn = allow && steps.some((s) => s.status === 'pending');
  } catch (e) {
    patch({ error: errorText(e) });
  } finally {
    patch({ answering: null });
  }
  if (carryOn) await run(id);
}

function discard() {
  ticket++;
  askingFor = null;
  patch({ plan: null, planning: false, answers: {}, error: null, stopped: false });
}

/** Stops the running plan (the plan card's Stop, or Esc in Watch mode). Steps not yet started stay pending. */
async function stop() {
  const plan = store.get().plan;
  if (!plan || store.get().stopping) return;
  patch({ stopping: true, stopped: true, error: null });
  try {
    await bridge.agent.stop(plan.id);
  } catch (e) {
    patch({ stopped: false, error: `Could not stop. ${errorText(e)}` });
  } finally {
    patch({ stopping: false });
    refreshLog();
  }
}

async function undo(entryId: string) {
  patch({ undoing: [...store.get().undoing, entryId] });
  try {
    const entry = await bridge.agent.undo(entryId);
    patch({ log: store.get().log.map((e) => (e.id === entry.id ? { ...entry } : e)) });
    return entry;
  } catch (e) {
    patch({ error: `Could not undo that. ${errorText(e)}` });
    return null;
  } finally {
    patch({ undoing: store.get().undoing.filter((x) => x !== entryId) });
    refreshLog();
  }
}

const actions = { setRequest, ask, run, answer, discard, undo, stop, toolOf, verdictOf, seenTools };

export function useAgent() {
  const state = useStore(store);
  useEffect(refreshLog, []);
  return { ...state, ...actions };
}

export type AgentController = ReturnType<typeof useAgent>;
