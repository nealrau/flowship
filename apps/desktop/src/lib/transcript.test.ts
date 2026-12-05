import { describe, expect, it } from 'vitest';
import {
  BURST_MS,
  STRIKE_HOLD_MS,
  WORD_ENTER_MS,
  WORD_LEAVE_MS,
  WORD_STAGGER_MS,
  advance,
  applyStages,
  applyText,
  createTranscript,
  keptText,
  nextChange,
  revealing,
  setLines,
  stepping,
  LINE_STEP_MS,
  MAX_SHOWN_WORDS,
  type Transcript,
  type TxWord,
} from './transcript';
import { lastDiffWork } from './word-diff';

describe('a very long dictation', () => {
  it('keeps a bounded number of words in the document, and each update costs the same', () => {
    let t = createTranscript(true);
    const all: string[] = [];
    let now = 1_000;
    let worst = 0;
    for (let chunk = 0; chunk < 100; chunk += 1) {
      for (let k = 0; k < 50; k += 1) all.push(`w${chunk * 50 + k}`);
      now += 500;
      t = advance(applyText(t, all.join(' '), now), now);
      worst = Math.max(worst, lastDiffWork());
      expect(t.words.length).toBeLessThanOrEqual(MAX_SHOWN_WORDS + 60);
    }
    expect(all).toHaveLength(5_000);
    // The newest words are the ones shown, in order.
    expect(keptText(t)).toBe(all.slice(-MAX_SHOWN_WORDS).join(' '));
    // The difference runs on the shown tail plus what is new, not on all 5,000 words.
    expect(worst).toBeLessThan(5_000);
    const started = performance.now();
    applyText(t, `${all.join(' ')} one more`, now + 500);
    expect(performance.now() - started).toBeLessThan(10);
  });
});

describe('the lines of the box', () => {
  it('step up by one line when a new line starts, for two frames', () => {
    let t = setLines(createTranscript(true), 1, 1_000);
    expect(stepping(t, 1_000)).toBe(false);
    t = setLines(t, 2, 1_100);
    expect(stepping(t, 1_100)).toBe(true);
    expect(stepping(t, 1_100 + LINE_STEP_MS - 1)).toBe(true);
    expect(stepping(t, 1_100 + LINE_STEP_MS)).toBe(false);
    // Fewer lines (a struck word left): no step.
    t = setLines(t, 1, 1_500);
    expect(stepping(t, 1_500)).toBe(false);
  });

  it('never step with reduced motion', () => {
    let t = setLines(createTranscript(false), 1, 1_000);
    t = setLines(t, 2, 1_100);
    expect(stepping(t, 1_100)).toBe(false);
  });
});

const T0 = 1_000;

function find(t: Transcript, text: string): TxWord | undefined {
  return t.words.find((w) => w.text === text);
}

function states(t: Transcript): string[] {
  return t.words.map((w) => `${w.text}:${w.state}`);
}

describe('the transcript keeps exactly the new text, unstruck', () => {
  it('after every snapshot, the words not struck are the text', () => {
    let t = createTranscript(true);
    const texts = ['send', 'send it', 'send it to Mark', 'send it to Marcus', 'send it to Marcus now', 'Send it to Marcus now.', 'Send it now.'];
    let now = T0;
    for (const text of texts) {
      t = applyText(t, text, now);
      expect(keptText(t)).toBe(text);
      now += 70;
      t = advance(t, now);
      expect(keptText(t)).toBe(text);
    }
  });

  it('a kept word keeps its identity and never reveals again', () => {
    let t = applyText(createTranscript(true), 'meet at three', T0);
    t = advance(t, T0 + 1000);
    const meet = find(t, 'meet');
    t = applyText(t, 'meet at four', T0 + 1000);
    expect(find(t, 'meet')?.id).toBe(meet?.id);
    expect(find(t, 'meet')?.state).toBe('shown');
    expect(revealing(t, find(t, 'meet') as TxWord, T0 + 1000)).toBe(false);
    expect(find(t, 'three')?.state).toBe('struck');
    expect(find(t, 'four')?.state).toBe('entering');
    // The replacement flows in where the struck word is.
    expect(t.words.map((w) => w.text)).toEqual(['meet', 'at', 'three', 'four']);
  });
});

describe('a struck word', () => {
  it('stays readable, then collapses, then is gone, on the named times', () => {
    let t = advance(applyText(createTranscript(true), 'a b c', T0), T0 + 1000);
    const at = T0 + 1000;
    t = applyText(t, 'a c', at);
    expect(find(t, 'b')?.state).toBe('struck');
    t = advance(t, at + STRIKE_HOLD_MS - 1);
    expect(find(t, 'b')?.state).toBe('struck');
    t = advance(t, at + STRIKE_HOLD_MS);
    expect(find(t, 'b')?.state).toBe('leaving');
    t = advance(t, at + STRIKE_HOLD_MS + WORD_LEAVE_MS);
    expect(find(t, 'b')).toBeUndefined();
    expect(states(t)).toEqual(['a:shown', 'c:shown']);
  });

  it('struck and then restored by a later snapshot comes back as it was, with no reveal', () => {
    let t = advance(applyText(createTranscript(true), 'send it to Mark', T0), T0 + 1000);
    const mark = find(t, 'Mark');
    t = applyText(t, 'send it to', T0 + 1000);
    expect(find(t, 'Mark')?.state).toBe('struck');
    t = applyText(t, 'send it to Mark', T0 + 1200);
    const back = find(t, 'Mark') as TxWord;
    expect(back.id).toBe(mark?.id);
    expect(back.state).toBe('shown');
    expect(revealing(t, back, T0 + 1200)).toBe(false);
    expect(t.words).toHaveLength(4);
    expect(keptText(t)).toBe('send it to Mark');
  });

  it('a word struck while it is still flowing in stays struck for the whole hold after it has appeared', () => {
    let t = applyText(createTranscript(true), 'um hello', T0);
    t = applyText(t, 'hello', T0);
    const um = find(t, 'um') as TxWord;
    expect(um.state).toBe('struck');
    t = advance(t, um.appear + WORD_ENTER_MS + STRIKE_HOLD_MS - 1);
    expect(find(t, 'um')?.state).toBe('struck');
  });
});

describe('a burst of new words', () => {
  it('flows in one after another in reading order', () => {
    const t = applyText(createTranscript(true), 'one two three', T0);
    const appear = t.words.map((w) => w.appear);
    expect(appear).toEqual([T0, T0 + WORD_STAGGER_MS, T0 + 2 * WORD_STAGGER_MS]);
    expect(t.words.every((w) => w.state === 'entering')).toBe(true);
  });

  it('is capped: a long burst still finishes within about 300 ms', () => {
    const text = Array.from({ length: 60 }, (_, i) => `w${i}`).join(' ');
    let t = applyText(createTranscript(true), text, T0);
    const appear = t.words.map((w) => w.appear);
    for (let k = 1; k < appear.length; k += 1) expect(appear[k] as number).toBeGreaterThan(appear[k - 1] as number);
    expect(Math.max(...appear) + WORD_ENTER_MS).toBeLessThanOrEqual(T0 + BURST_MS);
    t = advance(t, T0 + BURST_MS);
    expect(t.words.every((w) => w.state === 'shown')).toBe(true);
    expect(nextChange(t)).toBeNull();
  });
});

describe('the stages of one dictation', () => {
  const stages = ['um so let us meet at three actually four', 'so let us meet at three actually four', 'so let us meet at four', 'So let us meet at four.'];

  it('end on exactly the inserted text, and show what was heard and removed as struck', () => {
    const t = applyStages(createTranscript(true), stages, T0);
    expect(keptText(t)).toBe('So let us meet at four.');
    const struck = t.words.filter((w) => w.state === 'struck').map((w) => w.text);
    expect(struck).toEqual(expect.arrayContaining(['um', 'three', 'actually', 'so', 'four']));
    // Words a middle stage made and a later one changed never show at all.
    expect(t.words.filter((w) => w.state !== 'struck').map((w) => w.text)).toEqual(['So', 'let', 'us', 'meet', 'at', 'four.']);
  });

  it('flow in in reading order, struck ones included, within the burst cap', () => {
    const t = applyStages(createTranscript(true), stages, T0);
    const appear = t.words.map((w) => w.appear);
    for (let k = 1; k < appear.length; k += 1) expect(appear[k] as number).toBeGreaterThanOrEqual(appear[k - 1] as number);
    expect(Math.max(...appear) + WORD_ENTER_MS).toBeLessThanOrEqual(T0 + BURST_MS);
  });

  it('after live words from the recognizer, only the differences change', () => {
    let t = applyText(createTranscript(true), 'let us meet at three', T0);
    t = advance(t, T0 + 1000);
    const meet = find(t, 'meet');
    t = applyStages(t, ['let us meet at three', 'Let us meet at three.'], T0 + 1000);
    expect(find(t, 'meet')?.id).toBe(meet?.id);
    expect(keptText(t)).toBe('Let us meet at three.');
  });
});

describe('with reduced motion', () => {
  it('words appear at once, struck words show for a moment and then go at once', () => {
    let t = applyText(createTranscript(false), 'a b c', T0);
    expect(t.words.every((w) => w.state === 'shown' && w.appear === T0)).toBe(true);
    expect(t.words.some((w) => revealing(t, w, T0))).toBe(false);
    t = applyText(t, 'a c', T0 + 10);
    expect(find(t, 'b')?.state).toBe('struck');
    t = advance(t, T0 + 10 + STRIKE_HOLD_MS - 1);
    expect(find(t, 'b')?.state).toBe('struck');
    t = advance(t, T0 + 10 + STRIKE_HOLD_MS);
    expect(find(t, 'b')).toBeUndefined();
    expect(states(t)).toEqual(['a:shown', 'c:shown']);
  });

  it('never has a word in the leaving state', () => {
    let t = applyStages(createTranscript(false), ['um meet at three', 'meet at four'], T0);
    for (let now = T0; now < T0 + 2000; now += 25) {
      t = advance(t, now);
      expect(t.words.some((w) => w.state === 'leaving' || w.state === 'entering')).toBe(false);
    }
  });
});
