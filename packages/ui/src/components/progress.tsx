/*
 * ProgressBar and DownloadProgress: a stepped, segmented bar, and the model
 * download row built on it (name, size, percent, speed, state).
 *
 * The stepped fill comes from "8-bit XP Bar" by theorcdev on 21st.dev
 * (https://21st.dev/@theorcdev/components/8bit-xp-bar, from 8bitcn.com), which
 * wraps Radix Progress. Kept: role="progressbar" with aria-valuemin, max, now
 * and valuetext; an indeterminate state when the value is null; the retro
 * variant's idea that the bar fills in whole blocks (filled blocks =
 * value / max * count); a distinct finished state. Changed for FlowShip: no
 * Radix; block count comes from the measured width (4 px blocks, 2 px gaps)
 * so every block lands on whole pixels; the bar fills by floor, so it only
 * reads full when the download is done; the flashing yellow LEVEL UP banner
 * is replaced by a calm "Ready" with a check glyph; indeterminate is a
 * three-block runner that moves one block per step (static under reduced
 * motion); chunky 4 px borders become the stepped 1 px frame; the download row
 * and its states (queued, downloading, paused, verifying, complete, failed)
 * are new.
 */
import { useEffect, useId, useRef, type HTMLAttributes, type ReactNode } from 'react';
import { cn } from './cn';
import { PixelIcon } from '../icons/PixelIcon';
import { FrameLayer, dottedRule } from './pixel';
import { useElementWidth, useMotionAllowed } from './hooks';

const BLOCK = 4;
const GAP = 2;
const PITCH = BLOCK + GAP;
const INSET = 2;
const BLOCK_H = 8;
const BLOCKS = dottedRule(BLOCK, GAP, BLOCK_H);

export interface ProgressBarProps extends Omit<HTMLAttributes<HTMLDivElement>, 'children'> {
  /** Null shows the indeterminate runner. */
  value: number | null;
  max?: number;
  /** Spoken value, such as "26 percent, 412 MB of 1.6 GB". */
  valueText?: string;
  /** Dim the filled blocks (paused, failed). */
  quiet?: boolean;
}

export function ProgressBar({ value, max = 100, valueText, quiet = false, className, ...props }: ProgressBarProps) {
  const [measure, width] = useElementWidth<HTMLDivElement>();
  const runner = useRef<HTMLSpanElement | null>(null);
  const allowed = useMotionAllowed();
  const inner = Math.max(0, width - INSET * 2);
  const count = Math.max(1, Math.floor((inner + GAP) / PITCH));
  const used = count * PITCH - GAP;
  const offset = INSET + Math.floor((inner - used) / 2);
  const ratio = value === null ? 0 : Math.min(1, Math.max(0, value / max));
  const filled = Math.floor(ratio * count + 1e-9);
  const indeterminate = value === null;
  const runnerBlocks = Math.min(3, count);
  const lanes = count - runnerBlocks;

  useEffect(() => {
    const el = runner.current;
    if (!indeterminate || !el || !allowed || lanes <= 0) return;
    const animation = el.animate([{ transform: 'translateX(0px)' }, { transform: `translateX(${lanes * PITCH}px)` }], {
      duration: lanes * 70,
      iterations: Infinity,
      direction: 'alternate',
      easing: `steps(${lanes}, end)`,
    });
    return () => animation.cancel();
  }, [indeterminate, allowed, lanes]);

  return (
    <div
      ref={measure}
      role="progressbar"
      aria-valuemin={0}
      aria-valuemax={max}
      aria-valuenow={indeterminate ? undefined : Math.round((value ?? 0) * 100) / 100}
      aria-valuetext={valueText}
      data-state={indeterminate ? 'indeterminate' : ratio >= 1 ? 'complete' : 'loading'}
      className={cn('relative isolate h-3 w-full min-w-12', className)}
      {...props}
    >
      <FrameLayer className="[--frame-fill:var(--paper-sunken)]" />
      <span aria-hidden className="absolute block bg-rule" style={{ left: offset, top: INSET, width: used, height: BLOCK_H, ...BLOCKS }} />
      {!indeterminate && filled > 0 && (
        <span
          aria-hidden
          className={cn('absolute block', quiet ? 'bg-ink-faint' : 'bg-ink')}
          style={{ left: offset, top: INSET, width: filled * PITCH - GAP, height: BLOCK_H, ...BLOCKS }}
        />
      )}
      {indeterminate && (
        <span
          ref={runner}
          aria-hidden
          className="absolute block bg-ink"
          style={{ left: offset, top: INSET, width: runnerBlocks * PITCH - GAP, height: BLOCK_H, ...BLOCKS }}
        />
      )}
    </div>
  );
}

/* --------------------------------------------------------------- download */

export type DownloadState = 'queued' | 'downloading' | 'paused' | 'verifying' | 'complete' | 'failed';

/** Decimal units, as Finder shows them: 412 MB, 1.6 GB. */
export function formatBytes(bytes: number): string {
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let n = Math.max(0, bytes);
  let u = 0;
  while (n >= 1000 && u < units.length - 1) {
    n /= 1000;
    u++;
  }
  const digits = u === 0 || n >= 10 ? 0 : 1;
  return `${n.toFixed(digits)} ${units[u]}`;
}

function formatEta(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds <= 0) return '';
  if (seconds < 60) return 'under a minute left';
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `about ${minutes} min left`;
  return `about ${Math.floor(minutes / 60)} h ${minutes % 60} min left`;
}

export interface DownloadProgressProps extends Omit<HTMLAttributes<HTMLDivElement>, 'children'> {
  /** The model's name. */
  name: ReactNode;
  /** A quieter line under the name, such as the language or quality. */
  detail?: ReactNode;
  state: DownloadState;
  /** Bytes received so far. */
  received: number;
  /** Total bytes. */
  total: number;
  bytesPerSecond?: number;
  /** Shown when the state is failed. */
  error?: ReactNode;
  /** Buttons at the end of the meta row: pause, resume, retry, cancel. */
  actions?: ReactNode;
}

const STATE_WORD: Record<DownloadState, string> = {
  queued: 'Waiting',
  downloading: '',
  paused: 'Paused',
  verifying: 'Checking',
  complete: 'Ready',
  failed: 'Stopped',
};

export function DownloadProgress({ name, detail, state, received, total, bytesPerSecond, error, actions, className, ...props }: DownloadProgressProps) {
  const nameId = useId();
  const percent = total > 0 ? Math.floor((received / total) * 100) : 0;
  const sizes = `${formatBytes(received)} of ${formatBytes(total)}`;
  let meta: string;
  if (state === 'downloading') meta = [sizes, bytesPerSecond ? `${formatBytes(bytesPerSecond)}/s` : '', bytesPerSecond ? formatEta((total - received) / bytesPerSecond) : ''].filter(Boolean).join(', ');
  else if (state === 'queued') meta = `${formatBytes(total)}, starts after the current download`;
  else if (state === 'paused') meta = `${sizes}, paused`;
  else if (state === 'verifying') meta = `${formatBytes(total)}, checking the file`;
  else if (state === 'complete') meta = `${formatBytes(total)} on disk`;
  else meta = sizes;

  const value = state === 'verifying' ? null : state === 'complete' ? total : received;
  const spoken = state === 'downloading' ? `${percent} percent, ${sizes}` : `${STATE_WORD[state]}, ${meta}`;

  return (
    <div className={cn('flex w-full min-w-0 flex-col gap-2', className)} {...props}>
      <div className="flex items-start justify-between gap-4">
        <div className="flex min-w-0 flex-col gap-1">
          <span id={nameId} className="truncate font-pixel text-px-1 text-ink">
            {name}
          </span>
          {detail && <span className="truncate text-[13px] leading-5 text-ink-muted">{detail}</span>}
        </div>
        <span className="flex shrink-0 items-center gap-2 font-pixel text-px-1 text-ink">
          {state === 'complete' && <PixelIcon name="check" />}
          {state === 'failed' && <PixelIcon name="warning" />}
          {state === 'downloading' ? `${percent}%` : STATE_WORD[state]}
        </span>
      </div>
      <ProgressBar
        value={value}
        max={Math.max(1, total)}
        valueText={spoken}
        quiet={state === 'paused' || state === 'failed'}
        aria-labelledby={nameId}
      />
      <div className="flex min-h-6 items-center justify-between gap-4">
        <span className="min-w-0 truncate text-[13px] leading-5 text-ink-muted">{meta}</span>
        {actions && <span className="flex shrink-0 items-center gap-2">{actions}</span>}
      </div>
      {state === 'failed' && error && (
        <p className="flex items-start gap-2 text-[13px] leading-5 text-ink">
          <PixelIcon name="warning" className="mt-[2px]" />
          <span className="bg-mark px-1 text-on-mark">{error}</span>
        </p>
      )}
      <span aria-live="polite" className="sr-only">
        {state === 'complete' ? 'Download complete' : state === 'failed' ? 'Download stopped' : ''}
      </span>
    </div>
  );
}

export default ProgressBar;
