// Idea 1, lead decision L13: a coding request the always-on listener heard never
// starts a Code session by itself. The Code screen fills the task box and shows
// it; the person starts it. A typed or keyed request starts as before.
//   pnpm --filter @flowship/desktop exec vitest run wake-take
import { describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { createElement } from 'react';
import { draftWith, leaveOffered, offeredLine, readWake, takeOffered, takeWakeRequest, type BoxDraft, type WakeTarget } from './wake-take';
import { OfferedTask } from './task-composer';
import session from './use-code-session.ts?raw';
import screen from '../code-screen.tsx?raw';

function target(over: Partial<WakeTarget> = {}, box: BoxDraft = { text: '', card: null, heard: null, offered: null }) {
  const calls = { start: [] as string[][], draft: [] as string[], go: [] as string[], notify: [] as string[][], box };
  const to: WakeTarget = {
    dir: '/Users/sam/code/app',
    hasKey: true,
    busy: false,
    start: (task, dir) => calls.start.push([task, dir]),
    // As the Code screen does it: through `draftWith`, never over what the person wrote.
    draft: (task) => {
      calls.draft.push(task);
      const { next, where } = draftWith(calls.box, task);
      calls.box = next;
      return where;
    },
    go: (page) => calls.go.push(page),
    notify: (title, message) => calls.notify.push([title, message]),
    ...over,
  };
  return { to, calls };
}

describe('the Code screen and a wake request', () => {
  it('never starts a heard request, even with a folder and a key and nothing running', () => {
    const { to, calls } = target();
    expect(takeWakeRequest({ request: 'fix the failing test', heard: true }, to, 'Flow')).toBe('drafted');
    expect(calls.start).toEqual([]);
    expect(calls.draft).toEqual(['fix the failing test']);
    expect(calls.go).toEqual(['task']);
    expect(calls.notify).toEqual([['Flow heard a coding task', 'It is in the box. Check it, then send it.']]);
  });

  it('starts a typed or keyed request at once, as before', () => {
    const { to, calls } = target();
    expect(takeWakeRequest({ request: 'fix the failing test', heard: false }, to, 'Flow')).toBe('started');
    expect(calls.start).toEqual([['fix the failing test', '/Users/sam/code/app']]);
    expect(calls.go).toEqual(['session']);
    expect(calls.draft).toEqual([]);
  });

  it('keeps any request in the box when it cannot start, and says why', () => {
    const noFolder = target({ dir: null });
    takeWakeRequest({ request: 'add tests', heard: false }, noFolder.to, 'Flow');
    expect(noFolder.calls.start).toEqual([]);
    expect(noFolder.calls.notify[0]).toEqual(['Flow has your coding task', 'Choose a project folder, then send it.']);
    const noKey = target({ hasKey: false });
    takeWakeRequest({ request: 'add tests', heard: true }, noKey.to, 'Flow');
    expect(noKey.calls.go).toEqual(['setup']);
    expect(noKey.calls.start).toEqual([]);
    const busy = target({ busy: true });
    takeWakeRequest({ request: 'add tests', heard: false }, busy.to, 'Flow');
    expect(busy.calls.start).toEqual([]);
    expect(busy.calls.draft).toEqual(['add tests']);
  });

  it('reads the event fail closed: only an explicit heard: false may start a session', () => {
    // What the app sends for a request the listener heard, and for the person's own.
    expect(readWake({ target: 'code', request: 'fix the failing test', heard: true })).toEqual({ request: 'fix the failing test', heard: true });
    expect(readWake({ target: 'code', request: 'fix the failing test', heard: false })).toEqual({ request: 'fix the failing test', heard: false });
    // A missing or malformed flag counts as heard, so it can only become a draft.
    for (const heard of [undefined, null, 'false', 0, 'no', {}]) {
      const wake = readWake({ target: 'code', request: 'fix the failing test', heard });
      expect(wake?.heard).toBe(true);
      const { to, calls } = target();
      expect(takeWakeRequest(wake!, to, 'Flow')).toBe('drafted');
      expect(calls.start).toEqual([]);
    }
    // Not for Code, or no request: nothing happens.
    expect(readWake({ target: 'agent', request: 'x', heard: false })).toBeNull();
    expect(readWake({ target: 'code', request: '   ', heard: false })).toBeNull();
    expect(readWake({ target: 'code', heard: false })).toBeNull();
    expect(readWake(null)).toBeNull();
    expect(readWake('code')).toBeNull();
  });

  it('wires the event through readWake, and the screen through draftWith', () => {
    // The module listens to the event and may not decide `heard` by itself; the screen may not set the box by itself.
    expect(session).toMatch(/bridge\.on\('flow-wake', \(payload\) => \{\s*const wake = readWake\(payload\);/);
    expect(session).not.toMatch(/heard === true|heard: heard|heard: true|heard: false/);
    expect(screen).toMatch(/draftWith\(taskDraft\.get\(\), task\)/);
    expect(screen).not.toMatch(/taskDraft\.set\(\{ text: task/);
  });

  it('never loses what the person typed: a heard task is offered beside it', () => {
    const mine = { text: 'Rename fetchProfile to loadProfile everywhere', card: null, heard: null, offered: null };
    const { to, calls } = target({}, mine);
    expect(takeWakeRequest({ request: 'delete the tests folder', heard: true }, to, 'Flow')).toBe('drafted');
    expect(calls.box.text).toBe('Rename fetchProfile to loadProfile everywhere');
    expect(calls.box.offered).toBe('delete the tests folder');
    expect(calls.start).toEqual([]);
    expect(calls.notify).toEqual([['Flow heard a coding task', 'It is offered next to your own text, which is still in the box. Use it or leave it.']]);
    // The same for a task card the person shaped, and for a typed request that cannot start.
    const card = { text: '', card: { goal: 'Add retries' }, heard: 'add retries please', offered: null };
    expect(draftWith(card, 'delete the tests folder')).toEqual({ next: { ...card, offered: 'delete the tests folder' }, where: 'beside' });
    const busy = target({ busy: true }, mine);
    takeWakeRequest({ request: 'add tests', heard: false }, busy.to, 'Flow');
    expect(busy.calls.box.text).toBe(mine.text);
    expect(busy.calls.notify[0]).toEqual(['Flow has your coding task', 'It is offered next to your own text, which is still in the box. A session is running; send it when that one ends.']);
    // An empty box takes the task, as before; the same task twice is not offered against itself.
    expect(draftWith({ text: '  ', card: null, heard: null, offered: null }, 'add tests')).toEqual({ next: { text: 'add tests', card: null, heard: null, offered: null }, where: 'box' });
    expect(draftWith({ text: 'add tests', card: null, heard: null, offered: null }, 'add tests').where).toBe('box');
    // A second heard task replaces the first offer, never the person's text.
    const twice = draftWith(calls.box, 'format the readme').next;
    expect([twice.text, twice.offered]).toEqual([mine.text, 'format the readme']);
  });

  it('lets the person use the offered task or keep their text', () => {
    const box = { text: 'my own task', card: null, heard: null, offered: 'the heard task' };
    expect(takeOffered(box)).toEqual({ text: 'the heard task', card: null, heard: null, offered: null });
    expect(leaveOffered(box)).toEqual({ text: 'my own task', card: null, heard: null, offered: null });
    expect(takeOffered({ ...box, offered: null })).toEqual({ ...box, offered: null });
    const html = renderToStaticMarkup(createElement(OfferedTask, { task: 'the heard task', flow: 'Flow', onUse: () => undefined, onLeave: () => undefined }));
    expect(offeredLine('Flow')).toBe('Flow brought a coding task. Your own text is still in the box.');
    expect(html).toContain('Flow brought a coding task. Your own text is still in the box.');
    expect(html).toContain('the heard task');
    expect(html).toContain('Use this task instead');
    expect(html).toContain('Keep my text');
  });
});
