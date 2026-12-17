/*
 * RichText: what Flow writes, shown formatted (owner, 2026-12-17: "Responses
 * usually come back in MD format, so ensure you have a formatting system to
 * make it actually formatted. Add chatGPT dot-text reveal for things the
 * agents says on screen as well.").
 *
 * The Markdown models write is parsed into React elements here, never into
 * HTML strings, so nothing in a reply can inject markup or script. Covered:
 * paragraphs, headings (#, ##, ###), bullet and numbered lists, block quotes,
 * fenced code, a rule, and inline bold, italic, strike, code and links (a
 * link shows its words; the address is its title, and it is never followed
 * from here). Anything else stays as the text it is.
 *
 * The reveal: new words fade in, one after another, and a small pulsing dot
 * trails the last word while Flow is still writing (`streaming`) or the
 * reveal is still catching up. A reply that arrives whole is paced over about
 * a second, so it reads the same way as one that streams. Words already shown
 * never animate again, so a growing reply only moves at its end. Reduce
 * Motion shows every word at once and a still dot.
 */
import { Fragment, useEffect, useRef, useState, type ReactNode } from 'react';
import { cn } from '@ui/components/cn';

/* ------------------------------------------------------------- parsing */

export type Inline =
  | { t: 'text'; v: string }
  | { t: 'strong'; c: Inline[] }
  | { t: 'em'; c: Inline[] }
  | { t: 'del'; c: Inline[] }
  | { t: 'code'; v: string }
  | { t: 'link'; c: Inline[]; href: string };

export type Block =
  | { t: 'p'; c: Inline[] }
  | { t: 'h'; level: 1 | 2 | 3; c: Inline[] }
  | { t: 'ul'; items: Inline[][] }
  | { t: 'ol'; start: number; items: Inline[][] }
  | { t: 'quote'; c: Inline[] }
  | { t: 'pre'; v: string }
  | { t: 'hr' };

/** Inline Markdown into nodes. Unclosed markers stay as plain text. */
export function parseInline(src: string): Inline[] {
  const out: Inline[] = [];
  let text = '';
  const flush = () => {
    if (text) out.push({ t: 'text', v: text });
    text = '';
  };
  let i = 0;
  while (i < src.length) {
    const rest = src.slice(i);
    // `code`
    if (rest.charAt(0) === '`') {
      const end = rest.indexOf('`', 1);
      if (end > 1) {
        flush();
        out.push({ t: 'code', v: rest.slice(1, end) });
        i += end + 1;
        continue;
      }
    }
    // [words](address)
    if (rest.charAt(0) === '[') {
      const m = /^\[([^\]\n]+)\]\(([^)\s]+)\)/.exec(rest);
      if (m) {
        flush();
        out.push({ t: 'link', c: parseInline(m[1] ?? ''), href: m[2] ?? '' });
        i += m[0].length;
        continue;
      }
    }
    // **bold**, __bold__, ~~strike~~
    const pair = rest.startsWith('**') ? '**' : rest.startsWith('__') ? '__' : rest.startsWith('~~') ? '~~' : null;
    if (pair) {
      const end = rest.indexOf(pair, 2);
      if (end > 2 && rest.charAt(2) !== ' ') {
        flush();
        out.push({ t: pair === '~~' ? 'del' : 'strong', c: parseInline(rest.slice(2, end)) });
        i += end + 2;
        continue;
      }
    }
    // *italic*, _italic_ (an underscore inside a word, like file_name, is not one)
    if ((rest.charAt(0) === '*' || rest.charAt(0) === '_') && rest.charAt(1) && rest.charAt(1) !== ' ' && rest.charAt(1) !== rest.charAt(0)) {
      const before = i > 0 ? src.charAt(i - 1) : ' ';
      const wordy = rest.charAt(0) === '_' && /\w/.test(before);
      const end = rest.indexOf(rest.charAt(0), 1);
      if (!wordy && end > 1 && rest.charAt(end - 1) !== ' ' && !(rest.charAt(0) === '_' && /\w/.test(rest.charAt(end + 1)))) {
        flush();
        out.push({ t: 'em', c: parseInline(rest.slice(1, end)) });
        i += end + 1;
        continue;
      }
    }
    text += rest.charAt(0);
    i += 1;
  }
  flush();
  return out;
}

/** Block Markdown into blocks. An unclosed code fence (still streaming) keeps what it has. */
export function parseMarkdown(src: string): Block[] {
  const lines = src.replace(/\r\n?/g, '\n').split('\n');
  const blocks: Block[] = [];
  let para: string[] = [];
  const endPara = () => {
    if (para.length) blocks.push({ t: 'p', c: parseInline(para.join(' ')) });
    para = [];
  };
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i] ?? '';
    const trimmed = line.trim();
    if (/^```/.test(trimmed)) {
      endPara();
      const code: string[] = [];
      i++;
      while (i < lines.length && !/^```/.test((lines[i] ?? '').trim())) code.push(lines[i++] ?? '');
      blocks.push({ t: 'pre', v: code.join('\n') });
      continue;
    }
    if (!trimmed) {
      endPara();
      continue;
    }
    const h = /^(#{1,6})\s+(.*)$/.exec(trimmed);
    if (h) {
      endPara();
      blocks.push({ t: 'h', level: Math.min(3, (h[1] ?? '#').length) as 1 | 2 | 3, c: parseInline((h[2] ?? '').replace(/\s+#+$/, '')) });
      continue;
    }
    if (/^([-*_])(\s*\1){2,}$/.test(trimmed)) {
      endPara();
      blocks.push({ t: 'hr' });
      continue;
    }
    if (/^>\s?/.test(trimmed)) {
      endPara();
      const quote: string[] = [];
      while (i < lines.length && /^>\s?/.test((lines[i] ?? '').trim())) quote.push((lines[i++] ?? '').trim().replace(/^>\s?/, ''));
      i--;
      blocks.push({ t: 'quote', c: parseInline(quote.join(' ')) });
      continue;
    }
    const bullet = /^[-*+]\s+(.*)$/;
    const numbered = /^(\d{1,3})[.)]\s+(.*)$/;
    if (bullet.test(trimmed) || numbered.test(trimmed)) {
      endPara();
      const ordered = numbered.test(trimmed);
      const items: Inline[][] = [];
      const start = ordered ? Number(numbered.exec(trimmed)![1]) : 1;
      while (i < lines.length) {
        const raw = lines[i] ?? '';
        const l = raw.trim();
        const m = ordered ? numbered.exec(l) : bullet.exec(l);
        const lastItem = items[items.length - 1];
        if (m) items.push(parseInline((ordered ? m[2] : m[1]) ?? ''));
        else if (l && /^\s{2,}/.test(raw) && lastItem) items[items.length - 1] = [...lastItem, { t: 'text', v: ' ' }, ...parseInline(l)];
        else break;
        i++;
      }
      i--;
      blocks.push(ordered ? { t: 'ol', start, items } : { t: 'ul', items });
      continue;
    }
    para.push(trimmed);
  }
  endPara();
  return blocks;
}

/** The words a person reads, without any Markdown marks (for one-line spots, titles and counts). */
export function plainText(src: string): string {
  const walk = (nodes: Inline[]): string => nodes.map((n) => (n.t === 'text' || n.t === 'code' ? n.v : walk(n.c))).join('');
  return parseMarkdown(src)
    .map((b) => (b.t === 'hr' ? '' : b.t === 'pre' ? b.v : b.t === 'ul' || b.t === 'ol' ? b.items.map(walk).join('; ') : walk(b.c)))
    .filter(Boolean)
    .join(' ')
    .replace(/\s+/g, ' ')
    .trim();
}

const countWords = (s: string) => s.split(/\s+/).filter(Boolean).length;
function inlineWords(nodes: Inline[]): number {
  return nodes.reduce((n, x) => n + (x.t === 'text' || x.t === 'code' ? countWords(x.v) : inlineWords(x.c)), 0);
}
function blockWords(blocks: Block[]): number {
  return blocks.reduce((n, b) => n + (b.t === 'hr' ? 0 : b.t === 'pre' ? countWords(b.v) : b.t === 'ul' || b.t === 'ol' ? b.items.reduce((m, it) => m + inlineWords(it), 0) : inlineWords(b.c)), 0);
}

/** How many words the text has, counted exactly as the renderer draws them. */
export function wordCount(src: string, inline = false): number {
  return inline ? inlineWords(parseInline(plainInlineSource(src))) : blockWords(parseMarkdown(src));
}

/* -------------------------------------------------------------- reveal */

/** Words a second at most; a long reply speeds up so it is all in within `CATCH_UP_MS`. */
const WORDS_PER_SECOND = 45;
const CATCH_UP_MS = 1100;
/** One word's fade. */
export const FADE_MS = 220;

/** How many words to show `ms` after the reveal started, for `total` words. Pure, for tests. */
export function revealedAt(ms: number, total: number): number {
  if (ms <= 0) return 0;
  const rate = Math.max(WORDS_PER_SECOND, (total * 1000) / CATCH_UP_MS);
  return Math.min(total, Math.floor((ms * rate) / 1000) + 1);
}

function usePrefersReducedMotion(): boolean {
  const [reduced, setReduced] = useState(() => typeof window !== 'undefined' && window.matchMedia?.('(prefers-reduced-motion: reduce)').matches);
  useEffect(() => {
    const q = window.matchMedia?.('(prefers-reduced-motion: reduce)');
    if (!q) return;
    const on = () => setReduced(q.matches);
    q.addEventListener('change', on);
    return () => q.removeEventListener('change', on);
  }, []);
  return Boolean(reduced);
}

/** The number of words shown now: grows toward `total` at the reveal's pace, never goes back. */
function useRevealCount(total: number, on: boolean): number {
  const [shown, setShown] = useState(on ? 0 : total);
  const from = useRef({ at: 0, base: 0 });
  useEffect(() => {
    if (!on) {
      setShown(total);
      return;
    }
    if (shown >= total) return;
    from.current = { at: performance.now(), base: shown };
    let frame = 0;
    const tick = () => {
      const next = Math.min(total, from.current.base + revealedAt(performance.now() - from.current.at, total - from.current.base));
      setShown(next);
      if (next < total) frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
    // `shown` is read once when the target grows; the frame loop carries it on.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [total, on]);
  return Math.min(shown, total);
}

/** The pulsing dot that trails the words while Flow writes. */
export function WritingDot({ still }: { still?: boolean }) {
  return <span aria-hidden className={cn('ml-1 inline-block size-[7px] translate-y-[-1px] bg-current align-middle', still ? 'opacity-70' : 'rich-dot')} data-writing-dot />;
}

/* ------------------------------------------------------------ rendering */

interface Budget {
  /** Words left to show. */
  left: number;
  /** Index of the next word, to key the fade of words newly shown. */
  next: number;
  /** Words with an index at or past this fade in. */
  fadeFrom: number;
  animate: boolean;
}

function words(text: string, budget: Budget): ReactNode[] {
  const parts = text.split(/(\s+)/);
  const out: ReactNode[] = [];
  for (const part of parts) {
    if (!part) continue;
    if (/^\s+$/.test(part)) {
      if (budget.left > 0) out.push(part);
      continue;
    }
    if (budget.left <= 0) break;
    const index = budget.next++;
    budget.left--;
    out.push(
      budget.animate && index >= budget.fadeFrom ? (
        <span key={index} className="rich-word">
          {part}
        </span>
      ) : (
        part
      ),
    );
  }
  return out;
}

function inlines(nodes: Inline[], budget: Budget, key = ''): ReactNode[] {
  const out: ReactNode[] = [];
  nodes.forEach((n, i) => {
    if (budget.left <= 0) return;
    const k = `${key}${i}`;
    switch (n.t) {
      case 'text':
        out.push(<Fragment key={k}>{words(n.v, budget)}</Fragment>);
        break;
      case 'code':
        out.push(
          <code key={k} className="bg-white/10 px-1 font-mono text-[0.92em]">
            {words(n.v, budget)}
          </code>,
        );
        break;
      case 'strong':
        out.push(
          <strong key={k} className="font-semibold">
            {inlines(n.c, budget, `${k}.`)}
          </strong>,
        );
        break;
      case 'em':
        out.push(<em key={k}>{inlines(n.c, budget, `${k}.`)}</em>);
        break;
      case 'del':
        out.push(
          <del key={k} className="opacity-70">
            {inlines(n.c, budget, `${k}.`)}
          </del>,
        );
        break;
      case 'link':
        out.push(
          <span key={k} className="underline decoration-current/50 underline-offset-2" title={n.href}>
            {inlines(n.c, budget, `${k}.`)}
          </span>,
        );
        break;
    }
  });
  return out;
}

function blocksOf(blocks: Block[], budget: Budget, dot: ReactNode): ReactNode[] {
  const out: ReactNode[] = [];
  let lastShown = -1;
  const rendered = blocks.map((b, i) => {
    if (budget.left <= 0) return null;
    lastShown = i;
    switch (b.t) {
      case 'p':
        return { i, node: (d: ReactNode) => <p key={i}>{inlines(b.c, budget)}{d}</p> };
      case 'h': {
        const size = b.level === 1 ? 'text-[1.12em]' : b.level === 2 ? 'text-[1.06em]' : 'text-[1em]';
        return { i, node: (d: ReactNode) => <p key={i} className={cn('font-semibold', size)}>{inlines(b.c, budget)}{d}</p> };
      }
      case 'quote':
        return { i, node: (d: ReactNode) => <p key={i} className="border-l-2 border-current/40 pl-2 opacity-85">{inlines(b.c, budget)}{d}</p> };
      case 'pre':
        return {
          i,
          node: (d: ReactNode) => (
            <pre key={i} className="overflow-x-auto whitespace-pre-wrap bg-white/10 px-2 py-1 font-mono text-[0.9em]">
              {words(b.v, budget)}
              {d}
            </pre>
          ),
        };
      case 'hr':
        return { i, node: () => <hr key={i} className="border-current/25" /> };
      case 'ul':
      case 'ol': {
        const items = b.items.map((item, j) => (budget.left > 0 ? { j, c: inlines(item, budget, `${j}.`) } : null)).filter(Boolean) as { j: number; c: ReactNode[] }[];
        const List = b.t === 'ul' ? 'ul' : 'ol';
        return {
          i,
          node: (d: ReactNode) => (
            <List key={i} className={cn('flex flex-col gap-0.5 pl-4', b.t === 'ul' ? 'list-[square]' : 'list-decimal')} start={b.t === 'ol' ? b.start : undefined}>
              {items.map((it, n) => (
                <li key={it.j}>
                  {it.c}
                  {n === items.length - 1 ? d : null}
                </li>
              ))}
            </List>
          ),
        };
      }
    }
  });
  for (const r of rendered) if (r) out.push(r.node(r.i === lastShown ? dot : null));
  return out;
}

export interface RichTextProps {
  text: string;
  /** Flow is still writing: the dot stays after the last word. */
  streaming?: boolean;
  /** Fade new words in (the newest reply). Older lines show at once. */
  reveal?: boolean;
  /** One line: inline formatting only, blocks joined (cards, bubbles, titles). */
  inline?: boolean;
  className?: string;
}

/** Flow's words, formatted, revealed word by word with the writing dot. */
export function RichText({ text, streaming = false, reveal = false, inline = false, className }: RichTextProps) {
  const reduced = usePrefersReducedMotion();
  const animate = reveal && !reduced;
  const blocks = inline ? null : parseMarkdown(text);
  const flat = inline ? parseInline(plainInlineSource(text)) : null;
  const total = flat ? inlineWords(flat) : blockWords(blocks ?? []);
  const shown = useRevealCount(total, animate);
  // Words shown before this render keep still; only the ones just added fade.
  const settled = useRef(0);
  const fadeFrom = settled.current;
  useEffect(() => {
    settled.current = shown;
  }, [shown]);
  const writing = streaming || (animate && shown < total);
  const dot = writing ? <WritingDot still={reduced} /> : null;
  const budget: Budget = { left: shown, next: 0, fadeFrom, animate };
  if (flat) {
    return (
      <span className={className} data-rich-text>
        {inlines(flat, budget)}
        {dot}
      </span>
    );
  }
  return (
    <div className={cn('flex flex-col gap-1.5', className)} data-rich-text>
      {total === 0 && writing ? <p>{dot}</p> : blocksOf(blocks ?? [], budget, dot)}
    </div>
  );
}

/** A reply squeezed to one line: list markers, headings and quotes dropped, inline marks kept. */
function plainInlineSource(src: string): string {
  return src
    .replace(/\r\n?/g, '\n')
    .split('\n')
    .map((l) => l.trim().replace(/^(#{1,6}\s+|>\s?|[-*+]\s+|\d{1,3}[.)]\s+)/, ''))
    .filter((l) => l && !/^```/.test(l) && !/^([-*_])(\s*\1){2,}$/.test(l))
    .join(' ');
}
