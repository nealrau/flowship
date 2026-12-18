/*
 * Scheduled sessions (docs/schedule.md): a request Flow does later, on this
 * Mac or in the cloud. Mirrors src-tauri/src/schedule/mod.rs.
 */
import { invoke } from '@tauri-apps/api/core';

/** When: once at a wall-clock minute ("2026-12-19T15:00"), or each week on these days (0 Sunday to 6 Saturday) at a time ("09:00"). */
export type ScheduleWhen = { kind: 'once'; at: string } | { kind: 'weekly'; days: number[]; at: string };
export type SchedulePlace = 'mac' | 'cloud';

export interface ScheduledSession {
  id: string;
  request: string;
  when: ScheduleWhen;
  /** "Weekdays at 9:00 AM". */
  words: string;
  /** Its next time on the wall clock, or null when it is over or off. */
  next: string | null;
  place: SchedulePlace;
  on: boolean;
  /** "running", why a due session waits ("Waiting for the internet"), or null. */
  state: string | null;
  /** How it went last time; `at` in seconds since 1970. */
  last: { at: number; ok: boolean; text: string } | null;
}

export interface ScheduleSnapshot {
  sessions: ScheduledSession[];
  /** An Anthropic key is saved, so sessions can run in the cloud. */
  cloud: boolean;
  /** This Mac keeps working with its lid closed. */
  lid: boolean;
  /** The most one cloud run may spend, in US cents. */
  capCents: number;
}

/** What a sentence says about when. */
export interface ScheduleReading {
  when: ScheduleWhen;
  request: string;
  words: string;
}

export interface ScheduleEvents {
  schedules: ScheduleSnapshot;
}

export interface ScheduleBridge {
  list(): Promise<ScheduleSnapshot>;
  /** Reads "every weekday at 9 summarize the news"; null when it does not say when. */
  read(text: string): Promise<ScheduleReading | null>;
  add(request: string, when: ScheduleWhen, place: SchedulePlace): Promise<string>;
  set(id: string, on: boolean): Promise<void>;
  remove(id: string): Promise<void>;
  runNow(id: string): Promise<void>;
  /** macOS asks for an administrator's password. */
  setLid(on: boolean): Promise<void>;
}

export const scheduleTauri: ScheduleBridge = {
  list: () => invoke('schedule_list'),
  read: (text) => invoke('schedule_read', { text }),
  add: (request, when, place) => invoke('schedule_add', { request, when, place }),
  set: (id, on) => invoke('schedule_set', { id, on }),
  remove: (id) => invoke('schedule_remove', { id }),
  runNow: (id) => invoke('schedule_run', { id }),
  setLid: (on) => invoke('schedule_lid', { on }),
};

/** Browser preview: three sessions in memory. */
export function scheduleMock(emit: (event: 'schedules', payload: ScheduleSnapshot) => void): ScheduleBridge {
  let now: ScheduleSnapshot = {
    cloud: true,
    lid: false,
    capCents: 50,
    sessions: [
      { id: 'a', request: 'Summarize the tech news', when: { kind: 'weekly', days: [1, 2, 3, 4, 5], at: '09:00' }, words: 'Weekdays at 9:00 AM', next: '2026-12-21T09:00', place: 'cloud', on: true, state: null, last: { at: 1797602400, ok: true, text: 'Three stories today.\n\n1. A new battery passed a ten-year test.\n2. Two browsers agreed on one standard for passkeys.\n3. A telescope saw its first light.' } },
      { id: 'b', request: 'Upload this video to YouTube', when: { kind: 'once', at: '2026-12-18T23:00' }, words: 'Today at 11:00 PM', next: '2026-12-18T23:00', place: 'mac', on: true, state: 'Waiting for the internet', last: null },
      { id: 'c', request: 'Back up my notes folder', when: { kind: 'weekly', days: [0], at: '20:00' }, words: 'Every Sunday at 8:00 PM', next: null, place: 'mac', on: false, state: null, last: { at: 1797200000, ok: false, text: 'Stopped early. Waiting for more battery.' } },
    ],
  };
  const put = (next: Partial<ScheduleSnapshot>) => {
    now = { ...now, ...next };
    emit('schedules', now);
  };
  return {
    list: async () => now,
    read: async (text) => {
      const m = /^every weekday at (\d{1,2}),? (.+)$/i.exec(text.trim());
      return m ? { when: { kind: 'weekly', days: [1, 2, 3, 4, 5], at: `${m[1]!.padStart(2, '0')}:00` }, request: m[2]!, words: `Weekdays at ${m[1]}:00 AM` } : null;
    },
    add: async (request, when, place) => {
      const id = `s${now.sessions.length + 1}`;
      put({ sessions: [...now.sessions, { id, request, when, words: when.kind === 'once' ? when.at.replace('T', ' at ') : `At ${when.at}`, next: null, place, on: true, state: null, last: null }] });
      return id;
    },
    set: async (id, on) => put({ sessions: now.sessions.map((s) => (s.id === id ? { ...s, on } : s)) }),
    remove: async (id) => put({ sessions: now.sessions.filter((s) => s.id !== id) }),
    runNow: async (id) => put({ sessions: now.sessions.map((s) => (s.id === id ? { ...s, state: 'running' } : s)) }),
    setLid: async (lid) => put({ lid }),
  };
}
