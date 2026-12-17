/*
 * The speech bubble: FlowShip's only always-on surface. It appears at the
 * bottom centre while you dictate, never takes focus, and shows live audio
 * from the microphone. This file is a pure view; routes/bubble.tsx connects it
 * to the native bridge and the gallery renders every state.
 */
import { useEffect, useState, type ReactNode } from 'react';
import { VoiceOrb, type VoiceOrbState } from '@ui/components/orb/voice-orb';
import { Waveform } from '@ui/components/waveform';
import { CallHint, ModeBadge, waveStyle } from './voice-mode';
import { DotLoader, DOT_FRAMES } from '@ui/components/dot-flow';
import { cn } from '@ui/lib/utils';
import type { BubbleSnapshot, BubbleState } from '@/bridge/types';

export interface SpeechBubbleProps {
  snapshot: BubbleSnapshot;
  getLevel?: () => number;
  /** Show the live words while speaking (when the engine streams them). */
  showPartial?: boolean;
  onStop?: () => void;
  onCancel?: () => void;
  onUndo?: () => void;
  onCopy?: () => void;
  /** The error's fix (snapshot.action): Download or Retry. */
  onAction?: () => void;
  /**
   * The live transcript box (components/transcript-box.tsx), given the fixed
   * text it shows instead of the words when there is one (the heard request).
   * Used only when the snapshot says the live transcript is on.
   */
  renderTranscript?: (text?: string) => ReactNode;
  /** This recording is one of the first few: show how to call dictation and Flow under it. */
  callHint?: boolean;
  /** Reduce Motion: the mode badge changes at once instead of cross-fading. */
  reduced?: boolean;
  className?: string;
}

/** The paste shortcut in this system's own words: Ctrl+V on Windows, the Command key and V on macOS. */
export function pasteKeys(platform: string = typeof navigator === 'undefined' ? '' : navigator.userAgent): string {
  return /Windows/i.test(platform) ? 'Ctrl+V' : '\u2318V';
}

/** The popup's layout with the live transcript, in CSS px (the window is 440 by 200 while it is on, bubble.rs). */
export const LIVE_LAYOUT = { width: 400, header: 48, boxPad: 8, footer: 32, frame: 2, tail: 4, shadow: 2, windowPad: 12 } as const;

/** The states that show the live transcript box; the others stay compact. */
export function showsTranscript(snapshot: BubbleSnapshot): boolean {
  const { state } = snapshot;
  if (!snapshot.live) return false;
  if (state === 'error') return snapshot.action?.kind === 'stop-heard';
  // A password field: the box says so at once, and never shows a word.
  if (snapshot.secure) return state === 'listening' || state === 'handsfree' || state === 'command' || state === 'processing';
  return state === 'listening' || state === 'handsfree' || state === 'command' || state === 'processing' || state === 'inserted' || state === 'copied';
}

const ORB_STATE: Partial<Record<BubbleState, VoiceOrbState>> = {
  listening: 'listen',
  handsfree: 'listen',
  command: 'listen',
  processing: 'think',
  error: 'error',
};

const SPOKEN: Record<BubbleState, string> = {
  hidden: '',
  listening: 'Listening',
  handsfree: 'Listening hands-free',
  command: 'Listening for an edit to your selection',
  processing: 'Writing it down',
  inserted: 'Inserted',
  copied: 'Copied to the clipboard',
  cancelled: 'Cancelled',
  error: 'Something went wrong',
};

function formatElapsed(ms = 0): string {
  const s = Math.floor(ms / 1000);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
}

/** The bubble's tail, drawn on the pixel grid. o = ink outline, f = fill. */
const TAIL = ['offfffffo', '.offfffo.', '..offfo..', '...ofo...', '....o....'];

function Tail() {
  return (
    <svg width={9} height={5} viewBox="0 0 9 5" shapeRendering="crispEdges" aria-hidden className="absolute left-1/2 -translate-x-1/2" style={{ bottom: -4 }}>
      {TAIL.flatMap((row, y) =>
        [...row].map((c, x) =>
          c === '.' ? null : <rect key={`${x}-${y}`} x={x} y={y} width={1} height={1} fill={c === 'o' ? 'var(--ink)' : 'var(--paper-raised)'} />,
        ),
      )}
    </svg>
  );
}

function KeyButton({ children, onClick, label }: { children: ReactNode; onClick?: () => void; label: string }) {
  return (
    <button
      type="button"
      aria-label={label}
      onClick={onClick}
      className="px-frame font-pixel text-px-1 h-6 px-1.5 text-ink hover:[--frame-fill:var(--paper-sunken)] active:translate-y-px"
    >
      {children}
    </button>
  );
}

export function SpeechBubble({ snapshot, getLevel, showPartial, onStop, onCancel, onUndo, onCopy, onAction, renderTranscript, callHint = false, reduced = false, className }: SpeechBubbleProps) {
  const { state } = snapshot;
  const [undoLeft, setUndoLeft] = useState(3);

  useEffect(() => {
    if (state !== 'cancelled') return;
    setUndoLeft(3);
    const t = setInterval(() => setUndoLeft((n) => Math.max(0, n - 1)), 1000);
    return () => clearInterval(t);
  }, [state]);

  if (state === 'hidden') return null;

  const recording = state === 'listening' || state === 'handsfree' || state === 'command';
  const wide = state === 'copied' || (recording && showPartial && Boolean(snapshot.partial));
  let body: ReactNode;

  if (recording) {
    body = (
      <div className="flex h-12 items-center gap-3 px-2.5">
        <VoiceOrb state="listen" shape="drop" getLevel={getLevel} grid={16} scale={2} label={SPOKEN[state]} />
        {/* What the voice is for: Dictating, Flow (yellow) or Editing; it cross-fades when "Hey Flow" turns a dictation into a request. */}
        <ModeBadge kind={snapshot.kind} reduced={reduced} />
        <span style={waveStyle(snapshot.kind)} className="flex text-ink" data-voice-wave={snapshot.kind ?? 'dictation'}>
          <Waveform key={snapshot.kind ?? 'dictation'} level={getLevel} className="h-6 w-20" label="Microphone level" />
        </span>
        <span className="font-pixel text-px-1 w-10 text-right tabular-nums text-ink-muted">{formatElapsed(snapshot.elapsedMs)}</span>
        {state === 'handsfree' && (
          <span className="flex items-center gap-1.5">
            <button type="button" aria-label="Finish and insert" onClick={onStop} className="px-frame grid size-6 place-items-center hover:[--frame-fill:var(--paper-sunken)]">
              <span className="block size-2.5 bg-ink" />
            </button>
            <KeyButton label="Cancel" onClick={onCancel}>esc</KeyButton>
          </span>
        )}
      </div>
    );
    if (callHint) {
      body = (
        <div className="flex flex-col">
          {body}
          <CallHint className="px-2.5 pb-2 text-ink-muted" />
        </div>
      );
    }
  } else if (state === 'processing') {
    body = (
      <div className="flex h-12 items-center gap-3 px-2.5">
        <VoiceOrb state="think" shape="drop" grid={16} scale={2} label={SPOKEN.processing} />
        <DotLoader frames={DOT_FRAMES.transcribing} duration={110} className="text-ink" />
      </div>
    );
  } else if (state === 'inserted') {
    body = (
      <div className="flex min-h-12 items-center gap-2 px-3 py-1.5">
        <span aria-hidden className="block size-2 shrink-0 bg-moss" />
        <span className="max-w-[300px] font-pixel text-px-1 text-ink">{snapshot.message ?? 'Inserted'}</span>
      </div>
    );
  } else if (state === 'copied') {
    body = (
      <div className="flex w-80 flex-col gap-2 p-3">
        <p className="font-pixel text-px-1 text-ink">No text field here, so it is on your clipboard.</p>
        {snapshot.message && <p className="line-clamp-2 text-[13px] leading-5 text-ink-muted">{snapshot.message}</p>}
        <div className="flex items-center justify-between">
          <span className="font-pixel text-px-1 text-ink-faint">Paste with {pasteKeys()}</span>
          <KeyButton label="Copy again" onClick={onCopy}>copy</KeyButton>
        </div>
      </div>
    );
  } else if (state === 'cancelled') {
    body = (
      <div className="flex h-12 items-center gap-3 px-3">
        <span className="font-pixel text-px-1 text-ink-muted">Cancelled</span>
        {undoLeft > 0 && (
          <KeyButton label="Undo cancel" onClick={onUndo}>
            undo {undoLeft}
          </KeyButton>
        )}
      </div>
    );
  } else {
    body = (
      <div className={cn('flex items-center gap-2 bg-mark px-3 py-2 text-on-mark', snapshot.action ? 'w-[340px]' : 'max-w-80')}>
        <VoiceOrb state="error" shape="drop" grid={16} scale={1} />
        <span className="min-w-0 flex-1 font-pixel text-px-1">{snapshot.message ?? 'Something went wrong.'}</span>
        {snapshot.action && (
          <span className="shrink-0">
            <KeyButton label={snapshot.action.label} onClick={onAction}>
              {snapshot.action.label.toLowerCase()}
            </KeyButton>
          </span>
        )}
      </div>
    );
  }

  if (renderTranscript && showsTranscript(snapshot)) {
    const heard = state === 'error';
    let header: ReactNode = null;
    let footer: ReactNode = null;
    if (recording || state === 'processing' || state === 'inserted') header = body;
    else if (state === 'copied') {
      header = <p className="px-3 pt-3 pb-1 font-pixel text-px-1 text-ink">No text field here, so it is on your clipboard.</p>;
      footer = (
        <>
          <span className="font-pixel text-px-1 text-ink-faint">Paste with {pasteKeys()}</span>
          <KeyButton label="Copy again" onClick={onCopy}>
            copy
          </KeyButton>
        </>
      );
    }
    if (heard && snapshot.action) {
      footer = (
        <KeyButton label={snapshot.action.label} onClick={onAction}>
          {snapshot.action.label.toLowerCase()}
        </KeyButton>
      );
    }
    return (
      <div className={cn('px-shadow relative inline-block', className)} role="status" aria-live="polite" aria-label={SPOKEN[state]}>
        <div className="px-frame-lg relative flex w-[400px] flex-col">
          {header}
          <div className={cn('px-3', header ? 'pb-2' : 'pt-2 pb-2')}>{renderTranscript(heard || snapshot.secure ? (snapshot.message ?? '') : undefined)}</div>
          {footer && <div className="flex items-center justify-end gap-2 px-3 pb-2">{footer}</div>}
        </div>
        {!heard && <Tail />}
      </div>
    );
  }

  return (
    <div className={cn('px-shadow relative inline-block', className)} role="status" aria-live="polite" aria-label={SPOKEN[state]}>
      <div className={cn('px-frame-lg relative', wide && 'max-w-[360px]')}>{body}</div>
      {state !== 'error' && <Tail />}
      {recording && showPartial && snapshot.partial && (
        <p className="sr-only">{snapshot.partial}</p>
      )}
    </div>
  );
}

export const BUBBLE_STATES: BubbleState[] = ['listening', 'handsfree', 'command', 'processing', 'inserted', 'copied', 'cancelled', 'error'];
export const ORB_FOR_STATE = ORB_STATE;
