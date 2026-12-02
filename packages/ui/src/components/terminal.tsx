/*
 * Terminal: command output for Code mode, with real ANSI colors mapped onto
 * FlowShip tokens, and a header with wrap, follow, clear and copy.
 *
 * Adapted from "Terminal" by aadixc0de on 21st.dev (from chatcn,
 * https://21st.dev/@aadixc0de/components/terminal, https://chatcn.dev). Kept,
 * nearly line for line: the incremental ANSI parser (SGR bold, dim, underline,
 * inverse, strike, 16, 256 and truecolor mapped to a few tones; erase in line;
 * carriage return rewinds so progress bars collapse to their last frame;
 * backspace; OSC 8 links; cursor moves dropped; escape sequences split across
 * chunks); parsing only the appended text while streaming; follow mode (any
 * upward wheel, touch, key or scrollbar drag stops following, reaching the
 * bottom resumes, a ResizeObserver keeps the pin when lines rewrap); the
 * header with command, cwd, running state, elapsed time, duration and exit
 * code; wrap, follow, clear and copy; "show earlier lines" past maxLines; the
 * "latest output" jump with a count of unseen lines; Ctrl+C to interrupt;
 * the input line with history on the arrows, Ctrl+C to clear it and Ctrl+L
 * to clear the screen; a polite announcement when the command ends. Changed
 * for FlowShip: ANSI hues map to tokens: red becomes a mark highlight (red
 * means only "the mic is live"), green moss, yellow sepia, blue, magenta and
 * cyan slate, grays ink tones; output sits on paper so every hue passes AA in
 * both themes; text is Inkstep Mono at 16 px on 20 px rows; bold is ink
 * (pixel fonts are not synthesized bold) and italic is dropped; the rounded
 * card, Base UI tooltips and lucide icons become a stepped frame, title
 * attributes and FlowShip pixel icons; the streaming caret is a square block
 * that blinks on steps when output pauses; the exit code is a word plus a
 * glyph, never a red or green badge alone.
 */
import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type HTMLAttributes, type ReactNode, type RefObject } from 'react';
import { cn } from './cn';
import { PixelIcon } from '../icons/PixelIcon';
import { Button } from './button';
import { FrameLayer, PixelGlyph, PixelSpinner } from './pixel';

/* ------------------------------------------------------------- ANSI model */

type AnsiHue = 'red' | 'green' | 'amber' | 'blue' | 'purple' | 'teal';
type AnsiTone = 'strong' | 'default' | 'muted' | 'subtle' | AnsiHue;

interface AnsiStyle {
  bold?: boolean;
  dim?: boolean;
  italic?: boolean;
  underline?: boolean;
  inverse?: boolean;
  strike?: boolean;
  tone?: AnsiTone;
  background?: 'fill' | AnsiHue;
  href?: string;
}

interface AnsiSpan {
  text: string;
  style: AnsiStyle;
}

type AnsiLine = readonly AnsiSpan[];

function sameStyle(a: AnsiStyle, b: AnsiStyle) {
  return (
    a.bold === b.bold &&
    a.dim === b.dim &&
    a.italic === b.italic &&
    a.underline === b.underline &&
    a.inverse === b.inverse &&
    a.strike === b.strike &&
    a.tone === b.tone &&
    a.background === b.background &&
    a.href === b.href
  );
}

const ESC = '\u001b';
const BEL = '\u0007';

/** Tones for the 16 basic colors (0 to 7 normal, 8 to 15 bright). */
const BASIC: AnsiTone[] = ['subtle', 'red', 'green', 'amber', 'blue', 'purple', 'teal', 'default', 'subtle', 'red', 'green', 'amber', 'blue', 'purple', 'teal', 'strong'];
const HUES = new Set<AnsiTone>(['red', 'green', 'amber', 'blue', 'purple', 'teal']);
const asBackground = (tone: AnsiTone | undefined): AnsiStyle['background'] => (tone && HUES.has(tone) ? (tone as AnsiHue) : 'fill');

function rgbFor256(n: number): [number, number, number] {
  if (n >= 232) {
    const v = 8 + (n - 232) * 10;
    return [v, v, v];
  }
  const i = n - 16;
  const steps = [0, 95, 135, 175, 215, 255];
  return [steps[Math.floor(i / 36)] ?? 0, steps[Math.floor(i / 6) % 6] ?? 0, steps[i % 6] ?? 0];
}

function hueFor(angle: number): AnsiHue {
  if (angle < 20 || angle >= 330) return 'red';
  if (angle < 70) return 'amber';
  if (angle < 160) return 'green';
  if (angle < 200) return 'teal';
  if (angle < 260) return 'blue';
  return 'purple';
}

/** Saturated colors take the nearest hue; grays go by lightness. */
function toneForRgb(r: number, g: number, b: number): AnsiTone {
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const chroma = max - min;
  if (chroma > 60 && max > 80) {
    let h: number;
    if (max === r) h = ((g - b) / chroma) % 6;
    else if (max === g) h = (b - r) / chroma + 2;
    else h = (r - g) / chroma + 4;
    return hueFor((h * 60 + 360) % 360);
  }
  const l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
  if (l < 70) return 'subtle';
  if (l < 150) return 'muted';
  if (l < 225) return 'default';
  return 'strong';
}

function toneFor256(n: number): AnsiTone {
  if (n < 16) return BASIC[n] ?? 'default';
  const [r, g, b] = rgbFor256(n);
  return toneForRgb(r, g, b);
}

function readExtended(codes: number[], i: number): [AnsiTone | undefined, number] {
  const mode = codes[i + 1];
  if (mode === 5) return [toneFor256(codes[i + 2] ?? 0), i + 2];
  if (mode === 2) return [toneForRgb(codes[i + 2] ?? 0, codes[i + 3] ?? 0, codes[i + 4] ?? 0), i + 4];
  return [undefined, i];
}

function applySgr(style: AnsiStyle, params: string): AnsiStyle {
  const codes = params === '' ? [0] : params.split(/[;:]/).map((p) => (p === '' ? 0 : Number(p)));
  let next: AnsiStyle = { ...style };
  for (let i = 0; i < codes.length; i++) {
    const c = codes[i] ?? 0;
    if (c === 0) next = next.href ? { href: next.href } : {};
    else if (c === 1) next.bold = true;
    else if (c === 2) next.dim = true;
    else if (c === 3) next.italic = true;
    else if (c === 4) next.underline = true;
    else if (c === 7) next.inverse = true;
    else if (c === 9) next.strike = true;
    else if (c === 21 || c === 22) {
      next.bold = false;
      next.dim = false;
    } else if (c === 23) next.italic = false;
    else if (c === 24) next.underline = false;
    else if (c === 27) next.inverse = false;
    else if (c === 29) next.strike = false;
    else if (c >= 30 && c <= 37) next.tone = BASIC[c - 30];
    else if (c >= 90 && c <= 97) next.tone = BASIC[c - 90 + 8];
    else if (c === 39) next.tone = undefined;
    else if (c >= 40 && c <= 47) next.background = asBackground(BASIC[c - 40]);
    else if (c >= 100 && c <= 107) next.background = asBackground(BASIC[c - 100 + 8]);
    else if (c === 49) next.background = undefined;
    else if (c === 38) {
      const [tone, j] = readExtended(codes, i);
      next.tone = tone;
      i = j;
    } else if (c === 48) {
      const [tone, j] = readExtended(codes, i);
      next.background = asBackground(tone);
      i = j;
    }
  }
  for (const key of Object.keys(next) as (keyof AnsiStyle)[]) {
    if (next[key] === undefined || next[key] === false) delete next[key];
  }
  return next;
}

/** Incremental ANSI parser. Feed it chunks; read `lines`. Finished lines never change. */
export class AnsiParser {
  readonly done: AnsiLine[] = [];
  private current: AnsiSpan[] = [];
  private style: AnsiStyle = {};
  private pending = '';
  private rewind = false;

  get lines(): AnsiLine[] {
    return this.current.length > 0 ? [...this.done, this.current.slice()] : [...this.done];
  }

  private write(text: string) {
    if (!text) return;
    if (this.rewind) {
      this.current = [];
      this.rewind = false;
    }
    const last = this.current.at(-1);
    if (last && sameStyle(last.style, this.style)) this.current[this.current.length - 1] = { text: last.text + text, style: last.style };
    else this.current.push({ text, style: this.style });
  }

  private newline() {
    this.done.push(Object.freeze(this.current));
    this.current = [];
    this.rewind = false;
  }

  private backspace() {
    const last = this.current.at(-1);
    if (!last) return;
    const text = last.text.slice(0, -1);
    if (text) this.current[this.current.length - 1] = { text, style: last.style };
    else this.current.pop();
  }

  push(chunk: string) {
    const input = this.pending + chunk;
    this.pending = '';
    let text = '';
    let i = 0;
    const flush = () => {
      this.write(text);
      text = '';
    };
    while (i < input.length) {
      const ch = input[i] as string;
      if (ch === ESC) {
        const next = input[i + 1];
        if (next === undefined) {
          flush();
          this.pending = input.slice(i);
          return;
        }
        if (next === '[') {
          let j = i + 2;
          while (j < input.length && !/[@-~]/.test(input[j] as string)) j++;
          if (j >= input.length) {
            flush();
            this.pending = input.slice(i);
            return;
          }
          const final = input[j];
          const params = input.slice(i + 2, j);
          flush();
          if (final === 'm') this.style = applySgr(this.style, params);
          else if (final === 'K') {
            if (params === '2' || params === '' || params === '0') this.current = [];
          } else if (final === 'G' && (params === '' || params === '1')) this.rewind = true;
          i = j + 1;
          continue;
        }
        if (next === ']') {
          let j = i + 2;
          let end = -1;
          let terminator = 0;
          while (j < input.length) {
            if (input[j] === BEL) {
              end = j;
              terminator = 1;
              break;
            }
            if (input[j] === ESC && input[j + 1] === '\\') {
              end = j;
              terminator = 2;
              break;
            }
            j++;
          }
          if (end < 0) {
            flush();
            this.pending = input.slice(i);
            return;
          }
          flush();
          const body = input.slice(i + 2, end);
          if (body.startsWith('8;')) {
            const href = body.slice(body.indexOf(';', 2) + 1);
            const style = { ...this.style };
            if (href) style.href = href;
            else delete style.href;
            this.style = style;
          }
          i = end + terminator;
          continue;
        }
        i += 2;
        continue;
      }
      if (ch === '\n') {
        flush();
        this.newline();
      } else if (ch === '\r') {
        flush();
        if (input[i + 1] === '\n') {
          this.newline();
          i++;
        } else if (i + 1 >= input.length) this.pending = '\r';
        else this.rewind = true;
      } else if (ch === '\b') {
        flush();
        this.backspace();
      } else if (ch === '\t' || ch >= ' ') {
        text += ch;
      }
      i++;
    }
    flush();
  }

  toPlainText() {
    return this.lines.map((line) => line.map((s) => s.text).join('')).join('\n');
  }
}

/** Parses `text` incrementally: only the appended part is read; anything else starts over. */
function useAnsiLines(text: string) {
  const ref = useRef<{ parser: AnsiParser; text: string; generation: number } | null>(null);
  return useMemo(() => {
    let state = ref.current;
    const extendsPrevious = state !== null && text.length >= state.text.length && text.slice(Math.max(0, state.text.length - 64), state.text.length) === state.text.slice(-64);
    if (!state || !extendsPrevious) {
      state = { parser: new AnsiParser(), text: '', generation: (state?.generation ?? 0) + 1 };
      ref.current = state;
    }
    state.parser.push(text.slice(state.text.length));
    state.text = text;
    return { lines: state.parser.lines, parser: state.parser, generation: state.generation };
  }, [text]);
}

/* ------------------------------------------------------------ token color */

const TONE: Record<AnsiTone, string> = {
  strong: 'text-ink',
  default: 'text-ink',
  muted: 'text-ink-muted',
  subtle: 'text-ink-faint',
  red: 'bg-mark text-on-mark',
  green: 'text-moss',
  amber: 'text-sepia',
  blue: 'text-slate',
  purple: 'text-slate',
  teal: 'text-slate',
};

function spanClass(style: AnsiStyle) {
  if (style.inverse) return 'bg-ink text-paper';
  return cn(
    style.tone ? TONE[style.tone] : style.bold ? 'text-ink' : undefined,
    style.dim && !style.tone && 'text-ink-faint',
    style.underline && 'underline decoration-1 underline-offset-2',
    style.strike && 'line-through',
    // Fills sit on paper-raised, where every pigment and ink tone still passes 4.5:1.
    style.background === 'red' ? 'bg-mark text-on-mark' : style.background ? 'bg-paper-raised' : undefined,
  );
}

function Span({ span }: { span: AnsiSpan }) {
  const className = spanClass(span.style) || undefined;
  if (span.style.href && /^https?:\/\//.test(span.style.href)) {
    return (
      <a href={span.style.href} target="_blank" rel="noopener noreferrer" className={cn('underline decoration-1 underline-offset-2 hover:bg-paper-sunken', className)}>
        {span.text}
      </a>
    );
  }
  return className ? <span className={className}>{span.text}</span> : <>{span.text}</>;
}

/** A square block caret: solid while output flows, blinking on steps after a quiet moment. */
function Caret({ activity }: { activity: unknown }) {
  const [idle, setIdle] = useState(false);
  useEffect(() => {
    setIdle(false);
    const id = window.setTimeout(() => setIdle(true), 600);
    return () => window.clearTimeout(id);
  }, [activity]);
  // Solid while output flows; once it pauses, five hard blinks, then it rests solid (motion.md recipe 6).
  return <span aria-hidden className={cn('ml-px inline-block h-4 w-2 bg-ink align-[-3px]', idle && '[animation:px-blink_1s_steps(1,end)_5]')} />;
}

const Line = memo(function Line({ line, caret, activity }: { line: AnsiLine; caret?: boolean; activity?: unknown }) {
  return (
    <div className="min-h-5">
      {line.map((span, i) => (
        <Span key={i} span={span} />
      ))}
      {caret ? <Caret activity={activity} /> : null}
    </div>
  );
});

/* ----------------------------------------------------------------- follow */

const UP_KEYS = new Set(['ArrowUp', 'PageUp', 'Home']);

function useFollow({ follow: followProp, defaultFollow = true, onFollowChange }: { follow?: boolean; defaultFollow?: boolean; onFollowChange?: (follow: boolean) => void }) {
  const [followState, setFollowState] = useState(defaultFollow);
  const follow = followProp ?? followState;
  const [scroller, setScroller] = useState<HTMLElement | null>(null);
  const [content, setContent] = useState<HTMLElement | null>(null);
  const live = useRef({ follow, written: -1, lastTop: 0, onFollowChange });
  live.current.follow = follow;
  live.current.onFollowChange = onFollowChange;

  const setFollow = useCallback(
    (next: boolean) => {
      if (live.current.follow === next) return;
      live.current.follow = next;
      if (followProp === undefined) setFollowState(next);
      live.current.onFollowChange?.(next);
    },
    [followProp],
  );

  const pin = useCallback(() => {
    if (!scroller) return;
    scroller.scrollTop = scroller.scrollHeight;
    live.current.written = scroller.scrollTop;
    live.current.lastTop = scroller.scrollTop;
  }, [scroller]);

  useLayoutEffect(() => {
    if (follow) pin();
  }, [follow, pin]);

  useEffect(() => {
    const el = scroller;
    if (!el) return;
    const s = live.current;
    const onScroll = () => {
      const top = el.scrollTop;
      const ours = Math.abs(top - s.written) < 1.5;
      const atBottom = el.scrollHeight - top - el.clientHeight <= 8;
      if (!ours) {
        if (top < s.lastTop - 0.5 && !atBottom) setFollow(false);
        else if (atBottom && top > s.lastTop) setFollow(true);
        s.written = -1;
      }
      s.lastTop = top;
    };
    const onWheel = (event: WheelEvent) => {
      if (event.deltaY < 0 && el.scrollTop > 0) setFollow(false);
    };
    let touchY = 0;
    const onTouchStart = (event: TouchEvent) => {
      touchY = event.touches[0]?.clientY ?? 0;
    };
    const onTouchMove = (event: TouchEvent) => {
      const y = event.touches[0]?.clientY ?? 0;
      if (y - touchY > 4) setFollow(false);
      touchY = y;
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.target === el && (UP_KEYS.has(event.key) || (event.key === ' ' && event.shiftKey))) setFollow(false);
    };
    const observer = new ResizeObserver(() => {
      if (s.follow) pin();
    });
    observer.observe(el);
    if (content) observer.observe(content);
    el.addEventListener('scroll', onScroll, { passive: true });
    el.addEventListener('wheel', onWheel, { passive: true });
    el.addEventListener('touchstart', onTouchStart, { passive: true });
    el.addEventListener('touchmove', onTouchMove, { passive: true });
    el.addEventListener('keydown', onKeyDown);
    return () => {
      observer.disconnect();
      el.removeEventListener('scroll', onScroll);
      el.removeEventListener('wheel', onWheel);
      el.removeEventListener('touchstart', onTouchStart);
      el.removeEventListener('touchmove', onTouchMove);
      el.removeEventListener('keydown', onKeyDown);
    };
  }, [scroller, content, pin, setFollow]);

  return { scrollRef: setScroller, contentRef: setContent, follow, setFollow, pin };
}

/* ----------------------------------------------------------------- timing */

const NBSP = ' ';
function formatDuration(ms: number) {
  if (ms < 1000) return `${Math.max(1, Math.round(ms))}${NBSP}ms`;
  const s = ms / 1000;
  if (s < 10) return `${s.toFixed(1)}${NBSP}s`;
  if (s < 60) return `${Math.round(s)}${NBSP}s`;
  const t = Math.round(s);
  if (t < 3600) return `${Math.floor(t / 60)}${NBSP}m ${t % 60}${NBSP}s`;
  return `${Math.floor(t / 3600)}${NBSP}h ${Math.floor((t % 3600) / 60)}${NBSP}m`;
}

function useAutoTiming(running: boolean) {
  const [startedAt, setStartedAt] = useState<number>();
  const [durationMs, setDurationMs] = useState<number>();
  useEffect(() => {
    if (running) {
      setStartedAt(Date.now());
      setDurationMs(undefined);
    }
  }, [running]);
  useEffect(() => {
    if (!running && startedAt !== undefined && durationMs === undefined) setDurationMs(Date.now() - startedAt);
  }, [running, startedAt, durationMs]);
  return { startedAt, durationMs };
}

function useElapsed(startedAt: number | undefined, active: boolean) {
  const [now, setNow] = useState<number | null>(null);
  useEffect(() => {
    if (!active || startedAt === undefined) return;
    setNow(Date.now());
    const id = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, [active, startedAt]);
  if (!active || startedAt === undefined) return undefined;
  return Math.max(0, (now ?? startedAt) - startedAt);
}

/* ----------------------------------------------------------------- header */

function ExitTag({ code }: { code: number }) {
  const failed = code !== 0;
  return (
    <span className={cn('relative isolate inline-flex h-5 shrink-0 items-center gap-1 px-1 font-pixel text-px-1', failed ? 'text-on-mark' : 'text-ink-muted')}>
      <FrameLayer className={failed ? '[--frame-fill:var(--mark)]' : '[--frame-fill:var(--paper)] [--frame-color:var(--rule)]'} />
      <PixelIcon name={failed ? 'close' : 'check'} />
      {`exit ${code}`}
    </span>
  );
}

function HeaderToggle({ label, hint, pressed, onPressedChange, disabled, children }: { label: string; hint: string; pressed: boolean; onPressedChange: (pressed: boolean) => void; disabled?: boolean; children: ReactNode }) {
  return (
    <Button size="icon-sm" variant={pressed && !disabled ? 'secondary' : 'ghost'} aria-label={label} aria-pressed={pressed} title={hint} disabled={disabled} onClick={() => onPressedChange(!pressed)}>
      {children}
    </Button>
  );
}

function CopyButton({ value, disabled }: { value: () => string; disabled?: boolean }) {
  const [copies, setCopies] = useState(0);
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copies) return;
    setCopied(true);
    const id = window.setTimeout(() => setCopied(false), 1500);
    return () => window.clearTimeout(id);
  }, [copies]);
  return (
    <>
      <Button
        size="icon-sm"
        variant="ghost"
        aria-label={copied ? 'Copied' : 'Copy output'}
        title="Copy output"
        disabled={disabled}
        onClick={() => {
          navigator.clipboard
            ?.writeText(value())
            .then(() => setCopies((n) => n + 1))
            // Clipboard access can be refused (permissions, insecure context). Stay quiet.
            .catch(() => {});
        }}
      >
        <PixelIcon name={copied ? 'check' : 'copy'} />
      </Button>
      <span aria-live="polite" className="sr-only">
        {copied ? 'Copied' : ''}
      </span>
    </>
  );
}

/* ------------------------------------------------------------- input line */

function TerminalInput({ prompt, placeholder, onCommand, onClear, inputRef }: { prompt: ReactNode; placeholder?: string; onCommand: (command: string) => void; onClear: () => void; inputRef: RefObject<HTMLInputElement | null> }) {
  const [value, setValue] = useState('');
  const history = useRef<string[]>([]);
  const cursor = useRef(-1);
  const draft = useRef('');
  const recall = (index: number) => {
    const list = history.current;
    cursor.current = index;
    const next = index < 0 ? draft.current : (list[list.length - 1 - index] ?? '');
    setValue(next);
    requestAnimationFrame(() => inputRef.current?.setSelectionRange(next.length, next.length));
  };
  return (
    <div className="flex min-h-5 items-center gap-2">
      <span aria-hidden className="shrink-0 text-ink-faint select-none">
        {prompt}
      </span>
      <input
        ref={inputRef}
        value={value}
        onChange={(event) => {
          setValue(event.target.value);
          cursor.current = -1;
        }}
        onKeyDown={(event) => {
          if (event.nativeEvent.isComposing) return;
          if (event.key === 'Enter') {
            event.preventDefault();
            const command = value.trim();
            if (command) history.current = [...history.current.filter((c) => c !== command), command];
            cursor.current = -1;
            draft.current = '';
            setValue('');
            onCommand(command);
          } else if (event.key === 'ArrowUp') {
            if (history.current.length === 0) return;
            event.preventDefault();
            if (cursor.current === -1) draft.current = value;
            recall(Math.min(history.current.length - 1, cursor.current + 1));
          } else if (event.key === 'ArrowDown') {
            if (cursor.current === -1) return;
            event.preventDefault();
            recall(cursor.current - 1);
          } else if (event.ctrlKey && event.key === 'c' && !window.getSelection()?.toString()) {
            event.preventDefault();
            setValue('');
            cursor.current = -1;
          } else if (event.ctrlKey && event.key === 'l') {
            event.preventDefault();
            onClear();
          }
        }}
        placeholder={placeholder}
        aria-label="Command"
        spellCheck={false}
        autoCapitalize="off"
        autoComplete="off"
        autoCorrect="off"
        className="min-w-0 flex-1 bg-transparent p-0 font-pixel text-px-1 leading-5 text-ink caret-ink outline-none placeholder:text-ink-faint"
      />
    </div>
  );
}

/* --------------------------------------------------------------- terminal */

export interface TerminalProps extends Omit<HTMLAttributes<HTMLDivElement>, 'children' | 'title'> {
  /** Raw output, escape codes included. While streaming, pass the whole text so far. */
  text: string;
  /** The command that produced the output, shown after a $ in the header. */
  command?: string;
  /** Header label when there is no single command. */
  title?: ReactNode;
  cwd?: string;
  running?: boolean;
  exitCode?: number | null;
  durationMs?: number;
  startedAt?: number;
  wrap?: boolean;
  defaultWrap?: boolean;
  onWrapChange?: (wrap: boolean) => void;
  follow?: boolean;
  defaultFollow?: boolean;
  onFollowChange?: (follow: boolean) => void;
  /** Called by Clear and Ctrl+L. Without it, Clear hides the current lines locally. */
  onClear?: () => void;
  /** Adds an input line; called with the command on Enter. */
  onCommand?: (command: string) => void;
  /** Ctrl+C while running. */
  onInterrupt?: () => void;
  prompt?: ReactNode;
  placeholder?: string;
  height?: number | string;
  maxHeight?: number | string;
  /** Only the last maxLines render until asked for more. */
  maxLines?: number;
  hideHeader?: boolean;
  /** Extra header actions, before the built-in ones. */
  actions?: ReactNode;
}

export function Terminal({
  text,
  command,
  title,
  cwd,
  running = false,
  exitCode,
  durationMs,
  startedAt,
  wrap: wrapProp,
  defaultWrap = false,
  onWrapChange,
  follow: followProp,
  defaultFollow = true,
  onFollowChange,
  onClear,
  onCommand,
  onInterrupt,
  prompt = '$',
  placeholder,
  height,
  maxHeight = 320,
  maxLines = 1000,
  hideHeader = false,
  actions,
  className,
  ...props
}: TerminalProps) {
  const { lines, parser, generation } = useAnsiLines(text);
  const [wrapState, setWrapState] = useState(defaultWrap);
  const wrap = wrapProp ?? wrapState;
  const setWrap = (next: boolean) => {
    if (wrapProp === undefined) setWrapState(next);
    onWrapChange?.(next);
  };
  const { scrollRef, contentRef, follow, setFollow, pin } = useFollow({ follow: followProp, defaultFollow, onFollowChange });

  const [cleared, setCleared] = useState({ generation: 0, at: 0 });
  const clearedAt = cleared.generation === generation ? cleared.at : 0;
  const clear = () => {
    if (onClear) onClear();
    else setCleared({ generation, at: lines.length });
  };

  const [showAll, setShowAll] = useState(false);
  const visible = clearedAt > 0 ? lines.slice(clearedAt) : lines;
  const hidden = showAll ? 0 : Math.max(0, visible.length - maxLines);
  const shown = hidden > 0 ? visible.slice(hidden) : visible;

  const auto = useAutoTiming(running);
  const elapsed = useElapsed(startedAt ?? auto.startedAt, running);
  const duration = durationMs ?? auto.durationMs;
  const finished = !running && exitCode !== undefined && exitCode !== null;
  const failed = finished && exitCode !== 0;
  const empty = visible.length === 0;
  const interactive = onCommand !== undefined;
  const inputRef = useRef<HTMLInputElement | null>(null);

  const releasedAt = useRef<number | null>(null);
  if (follow || !running) releasedAt.current = null;
  else if (releasedAt.current === null) releasedAt.current = lines.length;
  const unseen = releasedAt.current === null ? 0 : Math.max(0, lines.length - releasedAt.current);

  const lastGeneration = useRef(generation);
  useEffect(() => {
    if (lastGeneration.current === generation) return;
    lastGeneration.current = generation;
    setFollow(true);
  }, [generation, setFollow]);

  useLayoutEffect(() => {
    if (follow) pin();
  }, [follow, pin, lines.length, text, wrap]);

  const rootRef = useRef<HTMLDivElement | null>(null);
  const hadFocus = useRef(false);
  useLayoutEffect(() => {
    if (!running && hadFocus.current) {
      hadFocus.current = false;
      const active = document.activeElement;
      if (!active || active === document.body || rootRef.current?.contains(active)) inputRef.current?.focus({ preventScroll: true });
    }
  }, [running]);

  const label = command ? `Output of ${command}` : typeof title === 'string' ? title : 'Terminal';

  return (
    <div
      ref={rootRef}
      data-state={running ? 'running' : failed ? 'failed' : finished ? 'done' : 'idle'}
      className={cn('relative isolate flex flex-col text-ink', className)}
      {...props}
    >
      <FrameLayer lg className="[--frame-fill:var(--paper)]" />
      {!hideHeader && (
        <div className="relative flex h-9 shrink-0 items-center gap-2 border-b border-ink pr-1 pl-3">
          <span className="grid size-4 shrink-0 place-items-center text-ink">
            {running ? <PixelSpinner /> : failed ? <PixelIcon name="warning" /> : <PixelIcon name="terminal" className="text-ink-muted" />}
          </span>
          <span className="flex min-w-0 flex-1 items-baseline gap-2 font-pixel text-px-1">
            {command ? (
              <span className="flex min-w-0 items-baseline gap-2">
                <span aria-hidden className="text-ink-faint select-none">
                  $
                </span>
                <span className="truncate text-ink">{command}</span>
              </span>
            ) : (
              <span className="truncate text-ink">{title ?? 'Terminal'}</span>
            )}
            {cwd && <span className="hidden min-w-0 shrink-[4] truncate text-ink-faint sm:inline">{cwd}</span>}
          </span>
          <span className="flex shrink-0 items-center gap-2 font-pixel text-px-1 text-ink-faint">
            {running ? (
              <span>{elapsed !== undefined && elapsed >= 1000 ? formatDuration(elapsed) : 'running'}</span>
            ) : finished ? (
              <>
                {duration !== undefined && <span>{formatDuration(duration)}</span>}
                <ExitTag code={exitCode as number} />
              </>
            ) : null}
          </span>
          <span className="flex shrink-0 items-center gap-1">
            {actions}
            <HeaderToggle label="Wrap lines" hint={wrap ? 'Scroll long lines' : 'Wrap long lines'} pressed={wrap} onPressedChange={setWrap}>
              <PixelGlyph name="wrap" />
            </HeaderToggle>
            <HeaderToggle label="Follow output" hint={follow ? 'Stop following output' : 'Follow output'} pressed={follow} onPressedChange={setFollow} disabled={!running}>
              <PixelIcon name="arrow-down" />
            </HeaderToggle>
            <Button size="icon-sm" variant="ghost" aria-label="Clear output" title={interactive ? 'Clear (Ctrl L)' : 'Clear'} disabled={empty} onClick={clear}>
              <PixelGlyph name="ban" />
            </Button>
            <CopyButton
              disabled={empty}
              value={() => (clearedAt > 0 ? visible.map((line) => line.map((s) => s.text).join('')).join('\n') : parser.toPlainText())}
            />
          </span>
        </div>
      )}

      <section
        ref={scrollRef}
        aria-label={label}
        tabIndex={0}
        onKeyDown={(event) => {
          if (event.ctrlKey && event.key === 'c' && running && onInterrupt) {
            if (window.getSelection()?.toString()) return;
            event.preventDefault();
            onInterrupt();
          }
        }}
        onMouseUp={() => {
          if (interactive && !running && !window.getSelection()?.toString()) inputRef.current?.focus({ preventScroll: true });
        }}
        style={{ height, maxHeight: height === undefined ? maxHeight : undefined }}
        className={cn(
          'relative min-h-0 overflow-auto px-3 py-2 font-pixel text-px-1 leading-5 [overflow-anchor:none] focus-visible:-outline-offset-4',
          wrap ? 'break-all whitespace-pre-wrap' : 'whitespace-pre',
        )}
      >
        <div ref={contentRef} className={cn(!wrap && 'w-max min-w-full')}>
          {hidden > 0 && (
            <button
              type="button"
              onClick={() => {
                setFollow(false);
                setShowAll(true);
              }}
              className="mb-1 cursor-pointer font-pixel text-px-1 text-ink-muted underline decoration-1 underline-offset-2 hover:text-ink"
            >
              Show {hidden.toLocaleString()} earlier {hidden === 1 ? 'line' : 'lines'}
            </button>
          )}
          {empty && !interactive ? (
            <div className="min-h-5 text-ink-faint">{running ? 'Waiting for output' : clearedAt > 0 ? 'Cleared' : 'No output'}</div>
          ) : (
            shown.map((line, i) => (
              <Line key={clearedAt + hidden + i} line={line} caret={running && i === shown.length - 1} activity={running && i === shown.length - 1 ? text.length : undefined} />
            ))
          )}
          {interactive && !running && (
            <TerminalInput
              prompt={prompt}
              placeholder={placeholder}
              onCommand={(value) => {
                hadFocus.current = true;
                setFollow(true);
                onCommand?.(value);
              }}
              onClear={clear}
              inputRef={inputRef}
            />
          )}
        </div>
      </section>

      {!follow && running && (
        <Button size="sm" raised className="absolute right-3 bottom-3" icon={<PixelIcon name="arrow-down" />} onClick={() => setFollow(true)} aria-label={unseen > 0 ? `Latest output, ${unseen} new ${unseen === 1 ? 'line' : 'lines'}` : 'Latest output'}>
          {unseen > 0 ? `${unseen} new ${unseen === 1 ? 'line' : 'lines'}` : 'Latest output'}
        </Button>
      )}

      <span aria-live="polite" className="sr-only">
        {finished ? (failed ? `Command failed with exit code ${exitCode}` : 'Command finished') : ''}
      </span>
    </div>
  );
}

export default Terminal;
