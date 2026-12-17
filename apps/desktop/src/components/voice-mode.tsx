/*
 * What the person's voice is for, made unmistakable wherever it shows (the
 * notch's listening wings, the dictation popup, Settings > Keyboard, Home):
 *
 * - Dictating: the words go where the cursor is (hold fn). A text caret with
 *   the voice beside it, in the app's neutral ink; the waveform in white.
 * - Flow: a request to Flow (fn + Control, "Hey Flow" while dictating, or
 *   typing in the notch). Flow's own mark, in Flow's yellow; the waveform
 *   tinted yellow.
 * - Editing: a voice edit of the selected text (fn + Option). A pen over a
 *   line of text, in the neutral ink.
 *
 * `voiceVisual` is the one mapping; `ModeBadge` draws the icon and label and
 * cross-fades when "Hey Flow" turns a dictation into a request mid-utterance
 * (instant with Reduce Motion).
 */
import type { CSSProperties } from 'react';
import { cn } from '@ui/components/cn';
import { Keycap } from '@ui/components/keycap';
import { PixelIcon } from '@ui/icons/PixelIcon';
import type { IconName } from '@ui/icons/icons';
import { FLOW } from '@/routes/main/agent/flow';

export type VoiceKind = 'dictation' | 'flow' | 'editing';

export interface VoiceVisual {
  kind: VoiceKind;
  icon: IconName;
  label: string;
  /** "ink": the app's neutral ink (white on the notch). "mark": Flow's yellow. */
  tint: 'ink' | 'mark';
}

export const VOICE_KINDS: readonly VoiceKind[] = ['dictation', 'flow', 'editing'];

/** The icon, label and tint of each kind. A snapshot without a kind is dictation. */
export function voiceVisual(kind: VoiceKind | undefined): VoiceVisual {
  switch (kind) {
    case 'flow':
      return { kind: 'flow', icon: 'agent', label: FLOW, tint: 'mark' };
    case 'editing':
      return { kind: 'editing', icon: 'voice-edit', label: 'Editing', tint: 'ink' };
    default:
      return { kind: 'dictation', icon: 'dictate', label: 'Dictating', tint: 'ink' };
  }
}

/** The text color class of a tint; `onBlack`: on the notch, where the neutral ink is white. */
export function tintClass(tint: VoiceVisual['tint'], onBlack = false): string {
  return tint === 'mark' ? 'text-mark' : onBlack ? 'text-white' : 'text-ink';
}

/** A waveform's colors for a kind: Flow's bars in yellow, its quiet bars a fainter yellow; dictation in white or ink. */
export function waveStyle(kind: VoiceKind | undefined): CSSProperties | undefined {
  if (voiceVisual(kind).tint !== 'mark') return undefined;
  return { color: 'var(--mark)', '--rule': 'color-mix(in srgb, var(--mark) 35%, transparent)', '--ink-faint': 'color-mix(in srgb, var(--mark) 65%, transparent)' } as CSSProperties;
}

/** How long the badge takes to cross-fade from one kind to the next. */
export const MODE_FADE_MS = 180;

/**
 * The kind's icon and label. Every kind is laid out in the same place and
 * only the current one is opaque, so a change is a cross-fade, never a jump.
 */
export function ModeBadge({ kind, onBlack = false, reduced = false, showLabel = true, className }: { kind: VoiceKind | undefined; onBlack?: boolean; reduced?: boolean; showLabel?: boolean; className?: string }) {
  const now = voiceVisual(kind);
  return (
    <span className={cn('relative inline-grid shrink-0 items-center', className)} role="img" aria-label={now.label} data-voice-kind={now.kind}>
      {VOICE_KINDS.map((k) => {
        const v = voiceVisual(k);
        const on = k === now.kind;
        return (
          <span
            key={k}
            aria-hidden
            className={cn('col-start-1 row-start-1 flex items-center gap-1', tintClass(v.tint, onBlack))}
            style={{ opacity: on ? 1 : 0, transition: reduced ? 'none' : `opacity ${MODE_FADE_MS}ms linear` }}
            data-voice-layer={k}
          >
            <PixelIcon name={v.icon} className="shrink-0" />
            {showLabel && <span className="font-pixel text-[11px] leading-4 whitespace-nowrap">{v.label}</span>}
          </span>
        );
      })}
    </span>
  );
}

/** The voice kind a bound function starts (Settings > Keyboard), or null for one that is not a voice mode. */
export function kindOfFunction(f: string): VoiceKind | null {
  switch (f) {
    case 'dictation':
    case 'hands-free':
      return 'dictation';
    case 'assistant':
      return 'flow';
    case 'voice-edit':
      return 'editing';
    default:
      return null;
  }
}

/** How to call each, as the person reads it and a screen reader hears it. */
export const CALL_HINT = `Hold fn to dictate · fn + Control for ${FLOW}`;

/** The dictation popup shows the call hint on the first few recordings only, then never. */
export const CALL_HINT_USES = 5;
export const CALL_HINT_KEY = 'flowship.callHintSeen';

/** Whether this recording shows the hint, given how many recordings showed it before. */
export function callHintFor(seen: number): boolean {
  return Number.isFinite(seen) && seen >= 0 && seen < CALL_HINT_USES;
}

/** "Hold fn to dictate · fn + Control for Flow", in key caps. `onBlack`: white caps on the notch. */
export function CallHint({ onBlack = false, className }: { onBlack?: boolean; className?: string }) {
  const caps = onBlack ? 'text-white [&_.px-frame]:[--frame-color:rgba(255,255,255,0.6)] [&_.px-frame]:[--frame-fill:transparent]' : undefined;
  return (
    <span role="note" aria-label={CALL_HINT} className={cn('flex min-w-0 flex-wrap items-center gap-x-1 gap-y-1 text-[12px] leading-4', className)} data-call-hint>
      <span aria-hidden className="flex items-center gap-1">
        Hold <Keycap k="fn" size="sm" className={caps} /> to dictate
      </span>
      <span aria-hidden>·</span>
      <span aria-hidden className="flex items-center gap-1">
        <Keycap k="fn" size="sm" className={caps} /> + <Keycap k="ctrl" size="sm" className={caps} /> for {FLOW}
      </span>
    </span>
  );
}
