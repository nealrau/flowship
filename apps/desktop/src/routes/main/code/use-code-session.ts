/*
 * One Code session at a time: start it, stream its 'code-event' events into a
 * terminal transcript, ask before anything that is not a read, answer through
 * bridge.code.respond, and stop it on request. The session, the project folder
 * and the task draft live in module stores, so switching modes mid-session
 * and coming back finds the transcript and any open question where they were.
 */
import { useEffect, useRef } from 'react';
import { bridge } from '@/bridge';
import type { CodeEvent, StructuredTask } from '@/bridge/types';
import { readWake, type WakeRequest } from './wake-take';
import { errorText } from '../agent/panel';
import { createStore, useStore } from '../agent/store';
import {
  assistantLine,
  decisionLine,
  doneLine,
  errorLine,
  isAutomatic,
  requestLine,
  resultLine,
  type TokenUsage,
  sessionStart,
  stoppedLine,
  type Decision,
  type ToolRequest,
} from './terminal-format';

export type SessionStatus = 'idle' | 'starting' | 'running' | 'done' | 'error' | 'stopped';

export interface Prompt {
  request: ToolRequest;
  decision: Decision | null;
  /** Answered by an earlier Always allow, without asking again. */
  auto?: boolean;
  /** The session stopped before this was answered. */
  stopped?: boolean;
}

export interface SessionState {
  id: string | null;
  status: SessionStatus;
  /** Header line for the terminal: the task's first line. */
  title: string;
  /** The folder the session works in. */
  folder: string;
  text: string;
  prompts: Prompt[];
  requests: Record<string, ToolRequest>;
  usage?: TokenUsage;
  error?: string;
  startedAt?: number;
  finishedAt?: number;
}

const IDLE: SessionState = { id: null, status: 'idle', title: '', folder: '', text: '', prompts: [], requests: {} };

const session = createStore<SessionState>(IDLE);

/** The chosen project folder, kept while the app runs. */
export const projectFolder = createStore<string | null>(null);

export interface CardDraft {
  goal: string;
  context: string;
  constraints: string;
  doneWhen: string;
}

/** The task being written: plain text, or a card shaped from speech or text. */
export const taskDraft = createStore<{ text: string; card: CardDraft | null; heard: string | null; offered: string | null }>({ text: '', card: null, heard: null, offered: null });

// Events that arrive before start() resolves wait here, by session.
const early = new Map<string, CodeEvent[]>();
// What "Always allow" covers in this session: a tool for edits, an exact command for commands.
const always = new Set<string>();
const alwaysKey = (request: ToolRequest) => (request.command ? `${request.tool}:${request.command}` : request.tool);

const now = () => session.get();
const commit = (next: SessionState) => session.set(next);

function answer(requestId: string, decision: Decision, auto = false) {
  const cur = now();
  const prompt = cur.prompts.find((p) => p.request.id === requestId);
  if (!cur.id || !prompt || prompt.decision || cur.status !== 'running') return;
  if (decision === 'always-allow') always.add(alwaysKey(prompt.request));
  // The decision goes on screen first: the reply can arrive before respond() resolves.
  commit({
    ...cur,
    text: cur.text + decisionLine(prompt.request, decision, auto),
    prompts: cur.prompts.map((p) => (p.request.id === requestId ? { ...p, decision, auto } : p)),
  });
  const sessionId = cur.id;
  // "Always" tells the session that later requests of this kind run without asking, so the model is told the truth.
  bridge.code.respond(sessionId, requestId, decision !== 'deny', decision === 'always-allow').catch((e: unknown) => {
    const latest = now();
    if (latest.id !== sessionId) return;
    commit({ ...latest, text: latest.text + errorLine(`Your answer did not reach the session. ${errorText(e)}`) });
  });
}

function apply(event: CodeEvent) {
  const cur = now();
  if (cur.status !== 'running') return;
  switch (event.kind) {
    case 'assistant-text':
      commit({ ...cur, text: cur.text + assistantLine(event.text) });
      return;
    case 'tool-request': {
      const request: ToolRequest = { id: event.id, tool: event.tool, summary: event.summary, command: event.command, path: event.path, diff: event.diff, risk: event.risk };
      const requests = { ...cur.requests, [request.id]: request };
      if (isAutomatic(request)) {
        commit({ ...cur, requests, text: cur.text + requestLine(request) });
        return;
      }
      commit({ ...cur, requests, text: cur.text + requestLine(request), prompts: [...cur.prompts, { request, decision: null }] });
      if (always.has(alwaysKey(request))) answer(request.id, 'always-allow', true);
      return;
    }
    case 'tool-result': {
      const request = cur.requests[event.id];
      const decision = cur.prompts.find((p) => p.request.id === event.id)?.decision ?? null;
      commit({ ...cur, text: cur.text + resultLine(event, request, decision) });
      return;
    }
    case 'done':
      commit({ ...cur, status: 'done', usage: event.usage, finishedAt: Date.now(), text: cur.text + doneLine(event.usage) });
      return;
    case 'error':
      commit({ ...cur, status: 'error', error: event.message, finishedAt: Date.now(), text: cur.text + errorLine(event.message) });
      return;
  }
}

const unlisten = bridge.on('code-event', ({ sessionId, event }) => {
  const cur = now();
  if (cur.id === sessionId) apply(event);
  else if (cur.status === 'starting') {
    const list = early.get(sessionId) ?? [];
    list.push(event);
    early.set(sessionId, list);
  }
});
import.meta.hot?.dispose(unlisten);

function taskTitle(task: StructuredTask | string): string {
  const first = (typeof task === 'string' ? task : task.goal).trim().split('\n')[0] ?? '';
  return first.length > 72 ? `${first.slice(0, 71)}...` : first || 'Code session';
}

async function start(task: StructuredTask | string, dir: string, providerName: string) {
  const status = now().status;
  if (status === 'starting' || status === 'running') return;
  always.clear();
  early.clear();
  commit({ ...IDLE, status: 'starting', title: taskTitle(task), folder: dir, startedAt: Date.now(), text: sessionStart(task, dir, providerName) });
  try {
    const { sessionId } = await bridge.code.start(task, dir);
    if (now().status !== 'starting') {
      // Stopped while starting: stop the session that did start.
      bridge.code.stop(sessionId).catch(() => {});
      return;
    }
    commit({ ...now(), id: sessionId, status: 'running' });
    const waiting = early.get(sessionId) ?? [];
    early.clear();
    for (const event of waiting) apply(event);
  } catch (e) {
    const cur = now();
    const message = errorText(e);
    commit({ ...cur, status: 'error', error: message, finishedAt: Date.now(), text: cur.text + errorLine(`The session did not start. ${message}`) });
  }
}

function stop() {
  const cur = now();
  if (cur.status !== 'running' && cur.status !== 'starting') return;
  commit({
    ...cur,
    status: 'stopped',
    finishedAt: Date.now(),
    text: cur.text + stoppedLine(),
    prompts: cur.prompts.map((p) => (p.decision ? p : { ...p, decision: 'deny', stopped: true })),
  });
  if (cur.id) bridge.code.stop(cur.id).catch(() => {});
}

function clear() {
  const status = now().status;
  if (status === 'running' || status === 'starting') return;
  commit(IDLE);
}

const actions = { start, answer, stop, clear };

export function useCodeSession() {
  return { session: useStore(session), ...actions };
}

// A coding request said after the wake word while dictating (D85), from a key,
// or heard by the always-on listener (marked `heard`), kept until the Code
// screen takes it: the window may still be opening when it arrives.
let wakeRequest: WakeRequest | null = null;
const WAKE_EVENT = 'flowship:code-wake';
const unlistenWake = bridge.on('flow-wake', (payload) => {
  const wake = readWake(payload);
  if (!wake) return;
  wakeRequest = wake;
  window.dispatchEvent(new Event(WAKE_EVENT));
});
import.meta.hot?.dispose(unlistenWake);

/** Calls `take` with a wake-word request for Code once `ready`, now and whenever one arrives. */
export function useWakeRequest(take: (wake: WakeRequest) => void, ready: boolean) {
  const latest = useRef(take);
  latest.current = take;
  useEffect(() => {
    if (!ready) return;
    const pull = () => {
      const request = wakeRequest;
      if (!request) return;
      wakeRequest = null;
      latest.current(request);
    };
    pull();
    window.addEventListener(WAKE_EVENT, pull);
    return () => window.removeEventListener(WAKE_EVENT, pull);
  }, [ready]);
}

export type CodeSession = ReturnType<typeof useCodeSession>;
