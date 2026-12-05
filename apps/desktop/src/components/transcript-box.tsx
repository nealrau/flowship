/*
 * The live transcript box inside the dictation popup: the words as they are
 * heard, and what FlowShip changes. New words flow in with the popup's
 * stepped pixel reveal (coarse blocks to full detail, whole device pixels);
 * a discarded word is struck with a hard pixel line and dims, stays readable,
 * then collapses in steps. Struck words are <del>, words an edit brought in
 * are <ins>, so assistive technology hears the edits; the popup's polite
 * status region announces the kept text once per change, never per frame.
 *
 * Three lines at most, the newest at the bottom: when a new line starts, the
 * lines step up one line height in two frames and the top one goes out of the
 * box (transform only, whole device pixels; not with reduced motion). The
 * visual words are hidden from assistive technology; the kept text is said
 * once, when the final text is in. The state is lib/transcript.ts;
 * routes/bubble.tsx keeps one per popup and forgets it when the popup is gone.
 * Nothing here logs the words.
 */
import { useCallback, useEffect, useInsertionEffect, useLayoutEffect, useRef, useState, type CSSProperties } from 'react';
import { useMotionAllowed } from '@ui/components/motion';
import { DITHER_25, DITHER_50, DITHER_75 } from '@ui/components/pixel';
import { cn } from '@ui/lib/utils';
import type { BubbleSnapshot } from '@/bridge/types';
import { snapToDevice, type PopupPhase } from './popup-motion';
import { LINE_STEP_MS, WORD_ENTER_MS, WORD_LEAVE_MS, advance, applyStages, applyText, createTranscript, nextChange, revealing, setLines, setMotion, stepping, type Transcript, type TxWord } from '@/lib/transcript';

/** One line of the box, in CSS px. */
export const LINE_PX = 20;
/** Lines the box shows at most. */
export const MAX_LINES = 3;
/** What the box says before the first word, when the words will come while the person speaks. */
export const PLACEHOLDER = 'Your words show here.';
/** What it says when the words come only at the end (no live words on this profile, or a recognizer without them). */
export const PLACEHOLDER_AT_END = 'Listening. Your words appear when you stop.';

/** The line the empty box shows: one place decides it, from whether live words will come. */
export function waitingLine(liveWords: boolean): string {
  return liveWords ? PLACEHOLDER : PLACEHOLDER_AT_END;
}

export const TX_CLASS = { enter: 'tx-in', leave: 'tx-out', struck: 'tx-struck', step: 'tx-step' } as const;

/** Block sizes of a word's reveal, coarse to fine, and its rise, in CSS px. */
const BLOCKS = [4, 2, 1] as const;
const RISES = [2, 1] as const;

/** The box's lengths for this device pixel ratio, snapped to whole device pixels. */
export function transcriptLengths(dpr: number): Record<string, string> {
  const vars: Record<string, string> = {};
  for (const b of BLOCKS) vars[`--tx-mask-${b}`] = `${Number((snapToDevice(b, dpr) * 2).toFixed(4))}px`;
  for (const r of RISES) vars[`--tx-rise-${r}`] = `${snapToDevice(r, dpr)}px`;
  vars['--tx-strike'] = `${snapToDevice(1, dpr)}px`;
  vars['--tx-strike-top'] = `${snapToDevice(LINE_PX / 2, dpr)}px`;
  // One device pixel, for rounding the collapse's edges onto the pixel grid.
  vars['--tx-device'] = `${Number((1 / (Number.isFinite(dpr) && dpr > 0 ? dpr : 1)).toFixed(4))}px`;
  vars['--tx-line'] = `${snapToDevice(LINE_PX, dpr)}px`;
  vars['--tx-line-half'] = `${snapToDevice(LINE_PX / 2, dpr)}px`;
  return vars;
}

const mask = (image: string, block: (typeof BLOCKS)[number]) => {
  const size = `var(--tx-mask-${block},${block * 2}px)`;
  return `-webkit-mask-image:${image};mask-image:${image};-webkit-mask-size:${size} ${size};mask-size:${size} ${size}`;
};
const rise = (px: (typeof RISES)[number] | 0) => `transform:translateY(${px === 0 ? '0px' : `var(--tx-rise-${px},${px}px)`})`;

/** The box's stylesheet: keyframes held one frame each (steps(1,jump-end)), and the struck look. */
export const TRANSCRIPT_CSS = [
  `@keyframes ${TX_CLASS.enter}{` +
    `0%{${rise(2)};${mask(DITHER_25, 4)}}` +
    `33.333%{${rise(1)};${mask(DITHER_50, 2)}}` +
    `66.667%{${rise(0)};${mask(DITHER_75, 1)}}` +
    `100%{${rise(0)};-webkit-mask-image:none;mask-image:none}}`,
  // The collapse's edges are rounded to whole device pixels.
  `@keyframes ${TX_CLASS.leave}{0%{clip-path:inset(0 round(nearest,34%,var(--tx-device,1px)) 0 0)}50%{clip-path:inset(0 round(nearest,67%,var(--tx-device,1px)) 0 0)}100%{clip-path:inset(0 100% 0 0);opacity:0}}`,
  // A new line: the lines step up from one line below, in two frames.
  `@keyframes ${TX_CLASS.step}{0%{transform:translateY(var(--tx-line,20px))}50%{transform:translateY(var(--tx-line-half,10px))}100%{transform:translateY(0px)}}`,
  `.${TX_CLASS.step}{animation:${TX_CLASS.step} ${LINE_STEP_MS}ms steps(1,jump-end) both}`,
  `.tx-word{display:inline-block;text-decoration:none}`,
  `.${TX_CLASS.enter}{animation:${TX_CLASS.enter} ${WORD_ENTER_MS}ms steps(1,jump-end) both}`,
  `.${TX_CLASS.leave}{animation:${TX_CLASS.leave} ${WORD_LEAVE_MS}ms steps(1,jump-end) forwards}`,
  `.${TX_CLASS.struck}{position:relative;color:var(--ink-faint)}`,
  `.${TX_CLASS.struck}::after{content:"";position:absolute;left:0;right:0;top:var(--tx-strike-top,10px);height:var(--tx-strike,1px);background:currentColor}`,
  `@media (prefers-reduced-motion: reduce){.${TX_CLASS.enter},.${TX_CLASS.leave},.${TX_CLASS.step}{animation:none}}`,
  `:root[data-motion="off"] .${TX_CLASS.enter},:root[data-motion="off"] .${TX_CLASS.leave},:root[data-motion="off"] .${TX_CLASS.step}{animation:none}`,
].join('\n');

export function ensureTranscriptStyles(): void {
  if (typeof document === 'undefined') return;
  let el = document.getElementById('flowship-transcript');
  if (!el) {
    el = document.createElement('style');
    el.id = 'flowship-transcript';
    document.head.append(el);
  }
  if (el.textContent !== TRANSCRIPT_CSS) el.textContent = TRANSCRIPT_CSS;
}

function Word({ t, word, now }: { t: Transcript; word: TxWord; now: number }) {
  const struck = word.state === 'struck' || word.state === 'leaving';
  const classes = cn('tx-word', struck && TX_CLASS.struck, revealing(t, word, now) && TX_CLASS.enter, word.state === 'leaving' && t.motion && TX_CLASS.leave);
  // The reveal waits for its turn in the burst, counted from when the word was made (and mounted).
  const style: CSSProperties | undefined = revealing(t, word, now) && word.appear > word.born ? { animationDelay: `${word.appear - word.born}ms` } : undefined;
  if (struck) {
    return (
      <del className={classes} style={style}>
        {word.text}
      </del>
    );
  }
  if (word.edit) {
    return (
      <ins className={classes} style={style}>
        {word.text}
      </ins>
    );
  }
  return (
    <span className={classes} style={style}>
      {word.text}
    </span>
  );
}

export interface TranscriptBoxProps {
  transcript: Transcript;
  now: number;
  /** A fixed line in place of the words (the heard request, a password field). */
  text?: string;
  /** Words will come while the person speaks: picks the empty box's line. */
  liveWords?: boolean;
  /** The final text, said once to assistive technology when it is in (never the live words). */
  announce?: string;
  /** The box measured how many lines its words take. */
  onLines?: (lines: number) => void;
}

/**
 * The box itself. The visual words are hidden from assistive technology
 * (they would be read twice and on every live change); `announce`, the final
 * text, is said once in the popup's polite status region.
 */
export function TranscriptBox({ transcript, now, text, liveWords = true, announce, onLines }: TranscriptBoxProps) {
  useInsertionEffect(ensureTranscriptStyles, []);
  const [lengths] = useState(() => transcriptLengths(typeof window === 'undefined' ? 1 : window.devicePixelRatio));
  const inner = useRef<HTMLParagraphElement | null>(null);
  const empty = text === undefined && transcript.words.length === 0;
  useLayoutEffect(() => {
    const el = inner.current;
    if (!el || !onLines) return;
    onLines(Math.max(1, Math.round(el.getBoundingClientRect().height / LINE_PX)));
  });
  return (
    <div className="relative overflow-hidden" style={{ ...(lengths as CSSProperties), height: LINE_PX * MAX_LINES }} data-transcript-box="">
      <div aria-hidden="true" className={cn('absolute inset-x-0 bottom-0', stepping(transcript, now) && TX_CLASS.step)}>
        <p ref={inner} dir="auto" className="font-pixel text-px-1 text-ink" style={{ lineHeight: `${LINE_PX}px` }}>
          {text !== undefined ? (
            text
          ) : empty ? (
            <span className="text-ink-faint">{waitingLine(liveWords)}</span>
          ) : (
            transcript.words.map((w, i) => (
              <span key={w.id}>
                {i > 0 ? ' ' : ''}
                <Word t={transcript} word={w} now={now} />
              </span>
            ))
          )}
        </p>
      </div>
      {text !== undefined ? <p className="sr-only">{text}</p> : announce ? <p className="sr-only">{announce}</p> : null}
    </div>
  );
}

const RECORDING = new Set(['listening', 'handsfree', 'command']);

/** A key for a list of stages, so the same stages are applied once. */
function stagesKey(snapshot: BubbleSnapshot): string | null {
  return snapshot.transcript?.length ? snapshot.transcript.map((s) => s.text).join('\u0000') : null;
}

/**
 * The transcript of the popup on screen, fed by its snapshots: the
 * recognizer's live words while recording, then the stages of the dictation.
 * A new recording starts it again; it is forgotten once the popup is hidden.
 * `clock` is for the gallery and tests.
 */
export function useLiveTranscript(
  snapshot: BubbleSnapshot,
  phase: PopupPhase,
  { reduced = false, clock = Date.now }: { reduced?: boolean; clock?: () => number } = {},
): { transcript: Transcript; now: number; onLines: (lines: number) => void } {
  const motion = useMotionAllowed() && !reduced;
  const [state, setState] = useState(() => ({ transcript: createTranscript(motion), now: clock() }));
  const last = useRef<{ recording: boolean; stages: string | null; partial: string | undefined }>({ recording: false, stages: null, partial: undefined });

  useEffect(() => {
    setState((s) => ({ ...s, transcript: setMotion(s.transcript, motion, clock()) }));
  }, [motion, clock]);

  useEffect(() => {
    if (phase !== 'hidden') return;
    last.current = { recording: false, stages: null, partial: undefined };
    setState({ transcript: createTranscript(motion), now: clock() });
  }, [phase, motion, clock]);

  useEffect(() => {
    if (!snapshot.live || snapshot.state === 'hidden') return;
    const now = clock();
    const recording = RECORDING.has(snapshot.state);
    const stages = stagesKey(snapshot);
    const prev = last.current;
    let t: ((s: Transcript) => Transcript) | null = null;
    if (recording && !prev.recording) {
      // A new recording: the box starts empty.
      t = () => createTranscript(motion);
    }
    if (recording && snapshot.partial && snapshot.partial !== prev.partial) {
      const partial = snapshot.partial;
      const start = t;
      t = (s) => applyText(start ? start(s) : s, partial, now);
    } else if (!recording && stages !== null && stages !== prev.stages) {
      const texts = (snapshot.transcript ?? []).map((s) => s.text);
      t = (s) => applyStages(s, texts, now);
    }
    last.current = { recording, stages, partial: snapshot.partial };
    if (t) {
      const step = t;
      setState((s) => ({ transcript: step(advance(s.transcript, now)), now }));
    }
  }, [snapshot, motion, clock]);

  // One timer, to the next change only; none while nothing moves.
  useEffect(() => {
    const at = nextChange(state.transcript);
    if (at === null) return;
    const id = setTimeout(
      () => {
        const now = clock();
        setState((s) => ({ transcript: advance(s.transcript, now), now }));
      },
      Math.max(0, at - clock()),
    );
    return () => clearTimeout(id);
  }, [state.transcript, clock]);

  const onLines = useCallback(
    (lines: number) => {
      setState((s) => {
        const transcript = setLines(s.transcript, lines, clock());
        return transcript === s.transcript ? s : { transcript, now: clock() };
      });
    },
    [clock],
  );

  return { ...state, onLines };
}
