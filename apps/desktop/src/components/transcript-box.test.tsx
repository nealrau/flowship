import { afterEach, describe, expect, it, vi } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import type { BubbleSnapshot } from '@/bridge/types';
import { advance, applyStages, applyText, createTranscript, STRIKE_HOLD_MS, type Transcript } from '@/lib/transcript';
import { diffWords, words } from '@/lib/word-diff';
import { SpeechBubble, showsTranscript } from './speech-bubble';
import { LINE_PX, MAX_LINES, PLACEHOLDER, PLACEHOLDER_AT_END, TRANSCRIPT_CSS, TX_CLASS, TranscriptBox, transcriptLengths, waitingLine } from './transcript-box';
import boxSource from './transcript-box.tsx?raw';
import modelSource from '../lib/transcript.ts?raw';
import diffSource from '../lib/word-diff.ts?raw';
import routeSource from '../routes/bubble.tsx?raw';
import settingsSource from '../routes/main/settings-sections.tsx?raw';

const T0 = 5_000;
const ANIMATION = [TX_CLASS.enter, TX_CLASS.leave];

function box(t: Transcript, now: number, text?: string): string {
  return renderToStaticMarkup(<TranscriptBox transcript={t} now={now} text={text} />);
}

function textOf(html: string): string {
  return html.replace(/<[^>]*>/g, ' ').replace(/&quot;/g, '"').replace(/\s+/g, ' ').trim();
}

describe('the transcript box', () => {
  const stages = ['um send it to Mark', 'send it to Mark', 'Send it to Marcus.'];

  it('strikes discarded words with del and marks edits with ins; the first words heard are plain', () => {
    const t = applyStages(createTranscript(true), stages, T0);
    const html = box(t, T0 + 10);
    expect(html).toMatch(/<del class="[^"]*tx-struck[^"]*"[^>]*>um<\/del>/);
    expect(html).toMatch(/<del class="[^"]*"[^>]*>Mark<\/del>/);
    expect(html).toMatch(/<ins class="[^"]*"[^>]*>Marcus\.<\/ins>/);
    expect(html).toMatch(/<span class="tx-word[^"]*"[^>]*>to<\/span>/);
  });

  it('hides the visual words from assistive technology, and says the final text once, never the live words', () => {
    // Corrected with the review of ca48b14: the visual words were read as well as the kept copy, and every live update was announced.
    const t = applyStages(createTranscript(true), stages, T0);
    const live = box(t, T0 + 10);
    expect(live).toContain('aria-hidden="true"');
    expect(live).not.toContain('sr-only');
    const final = renderToStaticMarkup(<TranscriptBox transcript={t} now={T0 + 10} announce="Send it to Marcus." />);
    expect(final).toContain('<p class="sr-only">Send it to Marcus.</p>');
    expect(final.match(/sr-only/g)).toHaveLength(1);
  });

  it('keeps right-to-left words in the spoken order', () => {
    const hebrew = 'שלום לכולם מה שלומכם';
    const t = applyText(createTranscript(true), hebrew, T0);
    const html = box(t, T0);
    expect(html).toContain('dir="auto"');
    expect(textOf(html)).toBe(hebrew);
  });

  it('shows the password field line at once, and no word', () => {
    const line = 'That is a password field, so FlowShip did not type there.';
    const html = box(createTranscript(true), T0, line);
    expect(textOf(html)).toContain(line);
    expect(html).not.toContain('tx-word');
  });

  it('shows three lines at most, the newest at the bottom', () => {
    expect(MAX_LINES).toBe(3);
    const t = applyText(createTranscript(true), Array.from({ length: 80 }, (_, i) => `word${i}`).join(' '), T0);
    const html = box(t, T0);
    expect(html).toContain(`height:${LINE_PX * MAX_LINES}px`);
    expect(html).toMatch(/class="relative overflow-hidden"/);
    expect(html).toContain('class="absolute inset-x-0 bottom-0"');
    expect(html).toContain(`line-height:${LINE_PX}px`);
  });

  it('says where the words will show before the first one, from whether live words will come', () => {
    expect(waitingLine(true)).toBe(PLACEHOLDER);
    expect(waitingLine(false)).toBe('Listening. Your words appear when you stop.');
    expect(textOf(renderToStaticMarkup(<TranscriptBox transcript={createTranscript(true)} now={T0} liveWords />))).toBe(PLACEHOLDER);
    expect(textOf(renderToStaticMarkup(<TranscriptBox transcript={createTranscript(true)} now={T0} liveWords={false} />))).toBe(PLACEHOLDER_AT_END);
  });

  it('with reduced motion renders no animation class at any moment', () => {
    let t = applyStages(createTranscript(false), stages, T0);
    for (let now = T0; now <= T0 + STRIKE_HOLD_MS + 200; now += 50) {
      t = advance(t, now);
      const html = box(t, now);
      for (const name of ANIMATION) expect(html).not.toContain(name);
    }
  });

  it('with motion, new words carry the reveal class and their turn', () => {
    const t = applyText(createTranscript(true), 'one two three', T0);
    const html = box(t, T0);
    expect(html.match(new RegExp(TX_CLASS.enter, 'g'))).toHaveLength(3);
    expect(html).toContain('animation-delay:40ms');
    expect(html).toContain('animation-delay:80ms');
  });

  it('shows a fixed line instead of words when given one (the heard request)', () => {
    const html = box(createTranscript(true), T0, 'Flow heard: "book the usual table". It starts in a few seconds.');
    expect(textOf(html)).toContain('Flow heard: "book the usual table"');
    expect(html).not.toContain('tx-word');
  });
});

describe('the popup with the live transcript', () => {
  const render = (snapshot: BubbleSnapshot) => renderToStaticMarkup(<SpeechBubble snapshot={snapshot} renderTranscript={(text) => <TranscriptBox transcript={createTranscript(true)} now={T0} text={text} />} />);
  const compact = (snapshot: BubbleSnapshot) => renderToStaticMarkup(<SpeechBubble snapshot={snapshot} />);

  const STATES: BubbleSnapshot[] = [
    { state: 'listening', elapsedMs: 1000, partial: '' },
    { state: 'processing' },
    { state: 'inserted', message: 'Inserted' },
    { state: 'copied', message: 'the text' },
    { state: 'error', message: 'Flow heard: "x". It starts in a few seconds.', action: { kind: 'stop-heard', label: 'Stop' } },
  ];

  it('the setting off gives the compact popup, exactly as without the box', () => {
    for (const s of STATES) expect(render(s)).toBe(compact(s));
  });

  it('the setting on shows the box in every dictation and request state', () => {
    for (const s of STATES) {
      const live = { ...s, live: true };
      expect(showsTranscript(live)).toBe(true);
      expect(render(live)).toContain('data-transcript-box');
    }
  });

  it('keeps the heard request\'s words and its Stop button', () => {
    const html = render({ ...STATES[4]!, live: true });
    expect(textOf(html)).toContain('Flow heard: "x". It starts in a few seconds.');
    expect(html).toContain('aria-label="Stop"');
  });

  it('other errors and a cancel stay compact even with the setting on', () => {
    for (const s of [{ state: 'error', message: 'Microphone is busy.' }, { state: 'cancelled' }] as BubbleSnapshot[]) {
      expect(render({ ...s, live: true })).toBe(compact({ ...s, live: true }));
    }
  });

  it('is one fixed width, so the box never changes the popup\'s width as words come', () => {
    expect(render({ ...STATES[0]!, live: true })).toContain('w-[400px]');
  });
});

describe('the transcript stylesheet', () => {
  const css = TRANSCRIPT_CSS;
  const keyframes = [...css.matchAll(/@keyframes[^{]+\{((?:[^{}]*\{[^{}]*\})*)[^{}]*\}/g)];
  const animated = keyframes.flatMap((m) =>
    [...(m[1] ?? '').matchAll(/\{([^{}]*)\}/g)].flatMap((b) =>
      (b[1] ?? '')
        .split(';')
        .map((d) => d.split(':')[0]?.trim())
        .filter((p): p is string => Boolean(p)),
    ),
  );

  it('animates only transform, opacity, clip-path or mask', () => {
    // The reveal, the collapse and the line step.
    expect(keyframes).toHaveLength(3);
    for (const p of animated) expect(p).toMatch(/^(transform|opacity|clip-path|(-webkit-)?mask(-image|-size)?)$/);
  });

  it('steps only, on the interface clock', () => {
    const timing = [...css.matchAll(/animation:[^;}]*/g)].map((m) => m[0]).filter((a) => !a.includes('none'));
    expect(timing.length).toBe(3);
    for (const a of timing) expect(a).toContain('steps(1,jump-end)');
    expect(css).not.toMatch(/\b(ease|ease-in|ease-out|ease-in-out|linear)\b|cubic-bezier|transition/);
  });

  it('uses none of the banned styles', () => {
    expect(css).not.toMatch(/blur|drop-shadow|box-shadow|gradient|glow|filter|scale\(|rotate/);
  });

  it('turns the motion off for reduced motion and the motion switch', () => {
    expect(css).toContain('@media (prefers-reduced-motion: reduce)');
    expect(css).toContain(':root[data-motion="off"]');
  });

  it('snaps the strike line, the blocks and the rise to whole device pixels', () => {
    for (const dpr of [1, 1.25, 1.5, 2]) {
      for (const [name, value] of Object.entries(transcriptLengths(dpr))) {
        const device = Number.parseFloat(value) * dpr;
        expect(Math.abs(device - Math.round(device)), `${name} at ${dpr}`).toBeLessThan(0.01);
      }
    }
    expect(transcriptLengths(1)['--tx-strike']).toBe('1px');
  });
});

describe('the words are never logged', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('no console call carries a word, through the difference, the state and the box', () => {
    const calls: unknown[][] = [];
    for (const method of ['log', 'info', 'warn', 'error', 'debug'] as const) {
      vi.spyOn(console, method).mockImplementation((...args: unknown[]) => {
        calls.push(args);
      });
    }
    const secret = 'transcript-canary-5e1 my bank pin';
    // A canary line proves the capture works: without it this test could not fail.
    console.info('transcript-test-canary-4b2');
    let t = applyText(createTranscript(true), secret, T0);
    t = applyStages(t, [secret, 'transcript-canary-5e1'], T0 + 10);
    box(advance(t, T0 + 2000), T0 + 2000);
    diffWords(words(secret), words('transcript-canary-5e1'));
    const logged = calls.map((c) => c.map(String).join(' ')).join('\n');
    expect(logged).toContain('transcript-test-canary-4b2');
    expect(logged).not.toContain('transcript-canary-5e1');
    expect(logged).not.toContain('bank pin');
  });

  it('the transcript code has no logging call at all', () => {
    for (const [name, source] of [
      ['transcript-box.tsx', boxSource],
      ['transcript.ts', modelSource],
      ['word-diff.ts', diffSource],
      ['bubble.tsx', routeSource],
    ] as const) {
      expect(source, name).not.toMatch(/console\.|\blog\(/);
    }
  });
});

describe('the gallery', () => {
  it('has the Live transcript section with a play control, every example twice, and the frame strip', async () => {
    const { LiveTranscriptSection } = await import('@/routes/gallery-transcript');
    const html = renderToStaticMarkup(<LiveTranscriptSection />);
    expect(html).toContain('id="live-transcript"');
    expect(html).toContain('>play</button>');
    for (const label of ['plain dictation', 'a recognizer revision', 'fillers removed', 'scratch that', 'a self-correction', 'a Medium cleanup rewrite', 'a long burst', 'the Agent request', 'the heard request with Stop']) {
      expect(html).toContain(label);
      expect(html).toContain(`${label}${label === 'scratch that' ? '&quot;' : ''}, reduced motion`);
    }
    expect(html).toContain('add, frame 3');
    expect(html).toContain('strike, collapse frame 2');
  });
});

describe('the setting', () => {
  it('is in Settings, Speech, on by default, and says what it shows and when (L47, L45)', async () => {
    // Corrected for L47: the line is the disclosure that the words are visible when the screen is shared.
    const { triggerDefaults } = await import('@/bridge/areas/triggers');
    const { LIVE_TRANSCRIPT_LABEL, LIVE_TRANSCRIPT_NOTE, LIVE_TRANSCRIPT_PACE, LiveTranscriptRow } = await import('@/routes/main/settings-sections');
    const { CHOICE_NAMES } = await import('@/routes/onboarding/device-choice');
    expect(triggerDefaults.liveTranscript).toBe(true);
    expect(LIVE_TRANSCRIPT_LABEL).toBe('Live transcript');
    expect(LIVE_TRANSCRIPT_NOTE).toBe('Shows your words as you speak, and the words FlowShip removes. People can see them if you share your screen.');
    // The profile names come from where they are defined.
    for (const name of Object.values(CHOICE_NAMES)) expect(LIVE_TRANSCRIPT_PACE).toContain(name);
    expect(LIVE_TRANSCRIPT_PACE).toContain('appear while you speak');
    expect(LIVE_TRANSCRIPT_PACE).toContain('appear when you stop');
    // The switch itself, as the Speech section draws it.
    const on = renderToStaticMarkup(<LiveTranscriptRow on onChange={() => undefined} />);
    expect(on).toContain('role="switch"');
    expect(on).toContain('aria-checked="true"');
    expect(textOf(on)).toContain('Live transcript');
    expect(textOf(on)).toContain(LIVE_TRANSCRIPT_NOTE);
    expect(renderToStaticMarkup(<LiveTranscriptRow on={false} onChange={() => undefined} />)).toContain('aria-checked="false"');
    // The section uses the row.
    expect(settingsSource).toContain('<LiveTranscriptRow');
  });
});
