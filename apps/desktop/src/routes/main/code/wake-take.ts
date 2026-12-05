/*
 * What the Code screen does with a coding request from the wake word or a
 * key (D85, idea 1). Pure, so the rule is tested without a window.
 */

/** A coding request handed to Code. `heard`: the always-on listener heard it. */
export interface WakeRequest {
  request: string;
  heard: boolean;
}

/**
 * Reads a `flow-wake` event. Only an explicit `heard: false` (the person
 * typed it, said it in their own dictation, or used a key) may start a
 * session. Anything else, a missing or malformed flag included, counts as
 * heard, so a mistake on the way here can only make Code more careful.
 */
export function readWake(payload: unknown): WakeRequest | null {
  if (typeof payload !== 'object' || payload === null) return null;
  const { target, request, heard } = payload as { target?: unknown; request?: unknown; heard?: unknown };
  if (target !== 'code' || typeof request !== 'string' || !request.trim()) return null;
  return { request, heard: heard !== false };
}

/** The part of the Code task box a wake request can change. */
export interface BoxDraft {
  text: string;
  card: unknown;
  heard: string | null;
  /** A task Flow brought that is offered next to what the person wrote. */
  offered: string | null;
}

/**
 * Puts a task Flow brought into the box. What the person wrote is never
 * lost: an empty box takes the task; a box with their text or their task
 * card keeps it, and the task is offered beside it for them to use or leave.
 */
export function draftWith<D extends BoxDraft>(draft: D, task: string): { next: D; where: 'box' | 'beside' } {
  const theirs = draft.text.trim() !== '' || draft.card !== null;
  if (!theirs) return { next: { ...draft, text: task, heard: null, offered: null }, where: 'box' };
  if (draft.text.trim() === task.trim() && draft.card === null) return { next: { ...draft, offered: null }, where: 'box' };
  return { next: { ...draft, offered: task }, where: 'beside' };
}

/** The person chose the offered task: it replaces what was in the box. */
export function takeOffered<D extends BoxDraft>(draft: D): D {
  return draft.offered === null ? draft : { ...draft, text: draft.offered, card: null, heard: null, offered: null };
}

/** The person left the offered task: their own text stays as it is. */
export function leaveOffered<D extends BoxDraft>(draft: D): D {
  return { ...draft, offered: null };
}

/** The line above an offered task. */
export function offeredLine(flow: string): string {
  return `${flow} brought a coding task. Your own text is still in the box.`;
}

export interface WakeTarget {
  /** The project folder, when one is chosen. */
  dir: string | null;
  /** A key is saved. */
  hasKey: boolean;
  /** A session is starting or running. */
  busy: boolean;
  start: (task: string, dir: string) => void;
  /** Puts the task in the box, or beside what the person wrote (`draftWith`). */
  draft: (task: string) => 'box' | 'beside';
  go: (page: 'task' | 'session' | 'setup') => void;
  notify: (title: string, message: string) => void;
}

/**
 * Starts the session, or leaves the task in the box (or beside the person's
 * own text) with one line that says why. A request the always-on listener
 * heard is never started here: anyone near the computer, a video included,
 * can say the wake word, and Code changes files (L13). The person starts it
 * with Send or Enter.
 */
export function takeWakeRequest(wake: WakeRequest, to: WakeTarget, flow: string): 'started' | 'drafted' {
  if (!wake.heard && to.dir && to.hasKey && !to.busy) {
    to.start(wake.request, to.dir);
    to.go('session');
    return 'started';
  }
  const where = to.draft(wake.request);
  const beside = 'It is offered next to your own text, which is still in the box.';
  to.go(to.hasKey ? 'task' : 'setup');
  if (wake.heard && to.hasKey && to.dir && !to.busy) {
    to.notify(`${flow} heard a coding task`, where === 'box' ? 'It is in the box. Check it, then send it.' : `${beside} Use it or leave it.`);
    return 'drafted';
  }
  const why = !to.hasKey ? 'Add a key, then send it.' : !to.dir ? 'Choose a project folder, then send it.' : 'A session is running; send it when that one ends.';
  to.notify(wake.heard ? `${flow} heard a coding task` : `${flow} has your coding task`, where === 'box' ? why : `${beside} ${why}`);
  return 'drafted';
}
