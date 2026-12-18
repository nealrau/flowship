/*
 * The bridge for a question Flow asks the person mid-task (src-tauri
 * agent/ask.rs): the front question as the notch and the Agent screen show
 * it, Tab opening it from the keyboard, and the answer going back.
 */
import { invoke } from '@tauri-apps/api/core';

/** A question Flow asks (`AskCard` in agent/ask.rs). */
export interface AskCard {
  id: string;
  planId: string;
  question: string;
  /** 2 to 4 choices, shown as A, B, C, D. */
  options: string[];
  /** A field to type another answer. */
  allowTyped: boolean;
  why: string | null;
  /** When it times out, in milliseconds since 1970. */
  expiresAt: number;
  /** Tab opens it now (keyboard answers are on and no approval comes first). */
  keys: boolean;
}

/** How the person answered: a choice by index, their own words, or a skip. */
export type AskAnswer = { choice: number } | { text: string } | { skip: true };

/** Events this area sends to the webviews: name to payload. */
export interface AskEvents {
  /** The front question, or null when none waits. */
  'agent-ask': AskCard | null;
  /** Tab opened question `id`: the notch's card takes the keyboard. */
  'agent-ask-keys': string;
}

/** Commands of this area, as `bridge.ask`. */
export interface AskBridge {
  answer(id: string, answer: AskAnswer): Promise<void>;
  /** The notch drew the card: Tab waits out its guard from now. */
  seen(id: string): Promise<void>;
  /** The front question now, for a page that just loaded. */
  now(): Promise<AskCard | null>;
}

const args = (id: string, a: AskAnswer) => ({ id, choice: 'choice' in a ? a.choice : null, text: 'text' in a ? a.text : null, skip: 'skip' in a ? true : null });

export const askTauri: AskBridge = {
  answer: (id, a) => invoke('agent_ask_answer', args(id, a)),
  seen: (id) => invoke('agent_ask_seen', { id }),
  now: () => invoke('agent_ask_now'),
};

/** A sample question for the browser preview (`?ask` on the page). */
export const SAMPLE_ASK: AskCard = {
  id: 'ask-1',
  planId: 'plan-sample',
  question: 'Two files match "Q3 report". Which one should I attach?',
  options: ['Q3 report final.pdf', 'Q3 report v2 (draft).pdf', 'Both'],
  allowTyped: true,
  why: 'Both were edited this week.',
  expiresAt: Date.now() + 5 * 60_000,
  keys: true,
};

/** What the mock sends: the question going away once answered. */
export interface AskEmit {
  (event: 'agent-ask', payload: AskCard | null): void;
}

/** Browser preview: `?ask` shows the sample question; answering clears it. */
export function askMock(emit: AskEmit): AskBridge {
  let now: AskCard | null = typeof location !== 'undefined' && new URLSearchParams(location.search).has('ask') ? SAMPLE_ASK : null;
  return {
    answer: async (id) => {
      if (now?.id !== id) throw new Error('That question is no longer waiting.');
      now = null;
      emit('agent-ask', null);
    },
    seen: async () => {},
    now: async () => now,
  };
}
