/*
 * DiffView: a unified diff with old and new line gutters, for Code mode's
 * approval prompts and review.
 *
 * New for FlowShip (no 21st.dev source). Added and removed lines never rely on
 * color alone: each carries a + or - marker, a spoken "added" or "removed",
 * a background step (added lines are raised, removed lines are sunken) and a
 * 2 px bar in a pigment (moss for added, sepia for removed). Hunk headers are
 * slate. Text is Inkstep Mono at 16 px on 20 px rows on paper, so the pigments
 * pass AA in both themes.
 */
import { useMemo, type HTMLAttributes } from 'react';
import { cn } from './cn';
import { PixelIcon } from '../icons/PixelIcon';
import { FrameLayer } from './pixel';

export type DiffLineKind = 'context' | 'add' | 'remove' | 'hunk';

export interface DiffLine {
  kind: DiffLineKind;
  text: string;
  oldNo?: number;
  newNo?: number;
}

export interface ParsedDiff {
  file?: string;
  lines: DiffLine[];
  added: number;
  removed: number;
}

/** Parses one file of a unified diff (git diff output). Header lines before the first hunk set the file name. */
export function parseUnifiedDiff(text: string): ParsedDiff {
  const lines: DiffLine[] = [];
  let file: string | undefined;
  let oldNo = 0;
  let newNo = 0;
  let added = 0;
  let removed = 0;
  let inHunk = false;
  for (const raw of text.replace(/\r\n/g, '\n').split('\n')) {
    const hunk = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@(.*)$/.exec(raw);
    if (hunk) {
      oldNo = Number(hunk[1]);
      newNo = Number(hunk[2]);
      inHunk = true;
      lines.push({ kind: 'hunk', text: raw });
      continue;
    }
    if (!inHunk) {
      const name = /^\+\+\+ (?:b\/)?(.+)$/.exec(raw) ?? /^diff --git a\/.+ b\/(.+)$/.exec(raw);
      if (name?.[1] && name[1] !== '/dev/null') file = name[1];
      continue;
    }
    if (raw.startsWith('\\')) continue; // "\ No newline at end of file"
    if (raw.startsWith('+')) {
      lines.push({ kind: 'add', text: raw.slice(1), newNo: newNo++ });
      added++;
    } else if (raw.startsWith('-')) {
      lines.push({ kind: 'remove', text: raw.slice(1), oldNo: oldNo++ });
      removed++;
    } else if (raw.startsWith(' ') || raw === '') {
      lines.push({ kind: 'context', text: raw.slice(1), oldNo: oldNo++, newNo: newNo++ });
    }
  }
  while (lines.length && lines[lines.length - 1]?.kind === 'context' && lines[lines.length - 1]?.text === '') lines.pop();
  return { file, lines, added, removed };
}

const ROW: Record<DiffLineKind, string> = {
  context: 'text-ink-muted',
  add: 'bg-paper-raised text-ink',
  remove: 'bg-paper-sunken text-ink-muted',
  hunk: 'bg-paper-sunken text-slate',
};

const SPOKEN: Partial<Record<DiffLineKind, string>> = { add: 'added: ', remove: 'removed: ' };

export interface DiffViewProps extends Omit<HTMLAttributes<HTMLDivElement>, 'children'> {
  /** A unified diff. Parsed with parseUnifiedDiff. */
  diff?: string;
  /** Or pre-parsed lines. */
  lines?: readonly DiffLine[];
  /** File name for the header. Taken from the diff when omitted. */
  file?: string;
  /** Wrap long lines instead of scrolling sideways. */
  wrap?: boolean;
  maxHeight?: number | string;
  /** Hide the file header. */
  bare?: boolean;
}

export function DiffView({ diff, lines: linesProp, file: fileProp, wrap = false, maxHeight = 320, bare = false, className, ...props }: DiffViewProps) {
  const parsed = useMemo(() => (linesProp ? null : parseUnifiedDiff(diff ?? '')), [diff, linesProp]);
  const lines = linesProp ?? parsed?.lines ?? [];
  const file = fileProp ?? parsed?.file;
  const added = parsed?.added ?? lines.filter((l) => l.kind === 'add').length;
  const removed = parsed?.removed ?? lines.filter((l) => l.kind === 'remove').length;
  const width = String(lines.reduce((m, l) => Math.max(m, l.oldNo ?? 0, l.newNo ?? 0), 0)).length;
  const gutter = `${Math.max(2, width) + 1}ch`;

  return (
    <div className={cn('relative isolate flex min-w-0 flex-col', className)} {...props}>
      <FrameLayer className="[--frame-fill:var(--paper)]" />
      {!bare && (
        <div className="flex h-8 shrink-0 items-center gap-2 border-b border-ink px-3 font-pixel text-px-1">
          <PixelIcon name="file-diff" className="text-ink-muted" />
          <span className="min-w-0 flex-1 truncate text-ink">{file ?? 'Changes'}</span>
          <span className="shrink-0 text-moss">+{added}</span>
          <span className="shrink-0 text-sepia">-{removed}</span>
          <span className="sr-only">
            {added} {added === 1 ? 'line' : 'lines'} added, {removed} removed
          </span>
        </div>
      )}
      <div
        role="group"
        aria-label={file ? `Changes to ${file}` : 'Changes'}
        tabIndex={0}
        className="min-h-0 overflow-auto py-1 font-pixel text-px-1 leading-5 focus-visible:-outline-offset-4"
        style={{ maxHeight }}
      >
        <div className={cn(!wrap && 'w-max min-w-full')}>
          {lines.map((line, i) => (
            <div key={i} className={cn('relative flex min-h-5', ROW[line.kind])}>
              {(line.kind === 'add' || line.kind === 'remove') && <span aria-hidden className={cn('absolute inset-y-0 left-0 w-0.5', line.kind === 'add' ? 'bg-moss' : 'bg-sepia')} />}
              {line.kind === 'hunk' ? (
                <span className="px-3">{line.text}</span>
              ) : (
                <>
                  <span aria-hidden className="shrink-0 pr-1 text-right text-ink-faint select-none" style={{ width: gutter }}>
                    {line.oldNo ?? ''}
                  </span>
                  <span aria-hidden className="shrink-0 pr-1 text-right text-ink-faint select-none" style={{ width: gutter }}>
                    {line.newNo ?? ''}
                  </span>
                  <span aria-hidden className={cn('w-[2ch] shrink-0 text-center select-none', line.kind === 'add' ? 'text-moss' : line.kind === 'remove' ? 'text-ink-muted' : 'text-transparent')}>
                    {line.kind === 'add' ? '+' : line.kind === 'remove' ? '-' : ' '}
                  </span>
                  <span className={cn('min-w-0 flex-1 pr-3', wrap ? 'break-all whitespace-pre-wrap' : 'whitespace-pre')}>
                    {SPOKEN[line.kind] && <span className="sr-only">{SPOKEN[line.kind]}</span>}
                    {line.text || ' '}
                  </span>
                </>
              )}
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}

export default DiffView;
