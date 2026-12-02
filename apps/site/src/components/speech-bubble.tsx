/*
 * The speech bubble as the site shows it: a faithful picture of the app's
 * bubble (apps/desktop/src/components/speech-bubble.tsx) built from the same
 * shared parts, the VoiceOrb, the Waveform and the DotLoader. The site cannot
 * import from the desktop app, so the layout is mirrored here.
 */
import type { ReactNode } from 'react';
import { VoiceOrb } from '@ui/components/orb/voice-orb';
import { Waveform } from '@ui/components/waveform';
import { DotLoader, DOT_FRAMES } from '@ui/components/dot-flow';
import { cn } from '@ui/lib/utils';
import { useDarkTheme } from '@site/lib/media';

export type DemoBubbleState = 'ready' | 'listening' | 'writing' | 'inserted' | 'short';

/** The bubble's tail, drawn on the pixel grid. o = ink outline, f = fill. */
const TAIL = ['offfffffo', '.offfffo.', '..offfo..', '...ofo...', '....o....'];

function Tail() {
  return (
    <svg
      width={9}
      height={5}
      viewBox="0 0 9 5"
      shapeRendering="crispEdges"
      aria-hidden="true"
      className="absolute left-1/2 -translate-x-1/2"
      style={{ bottom: -4 }}
    >
      {TAIL.flatMap((row, y) =>
        [...row].map((c, x) =>
          c === '.' ? null : <rect key={`${x}-${y}`} x={x} y={y} width={1} height={1} fill={c === 'o' ? 'var(--ink)' : 'var(--paper-raised)'} />,
        ),
      )}
    </svg>
  );
}

const elapsed = (ms: number) => {
  const s = Math.floor(ms / 1000);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
};

export function DemoBubble({
  state,
  getLevel,
  elapsedMs = 0,
  label,
  still = false,
  className,
}: {
  state: DemoBubbleState;
  getLevel: () => number;
  elapsedMs?: number;
  /** A mode label, shown the way the app shows one when a Smart mode kicks in. */
  label?: string;
  /** Motion is off: the waveform holds a centred hump instead of scrolling. */
  still?: boolean;
  className?: string;
}) {
  // The still orb never redraws on its own, so it is re-created when the theme flips.
  const dark = useDarkTheme();
  let body: ReactNode;
  if (state === 'listening') {
    body = (
      <div className="flex h-12 items-center gap-3 px-2.5">
        <VoiceOrb state="listen" shape="drop" getLevel={getLevel} grid={16} scale={2} label="Listening (simulated)" />
        {label && <span className="label-px text-ink-muted">{label}</span>}
        <Waveform level={getLevel} reducedMotion={still || undefined} className="h-6 w-24 text-live sm:w-28" label="Simulated microphone level" />
        <span className="label-px w-10 text-right tabular-nums text-ink-muted">{elapsed(elapsedMs)}</span>
      </div>
    );
  } else if (state === 'writing') {
    body = (
      <div className="flex h-12 items-center gap-3 px-2.5">
        <VoiceOrb state="think" shape="drop" grid={16} scale={2} label="Writing it down" />
        <DotLoader frames={DOT_FRAMES.transcribing} duration={110} className="text-ink" />
      </div>
    );
  } else if (state === 'inserted') {
    body = (
      <div className="flex h-12 items-center gap-2 px-3">
        <span aria-hidden="true" className="block size-2 bg-moss" />
        <span className="label-px text-ink">Inserted</span>
      </div>
    );
  } else if (state === 'short') {
    body = (
      <div className="flex h-12 items-center gap-2 px-3">
        <span className="label-px text-ink">Hold while you talk</span>
      </div>
    );
  } else {
    body = (
      <div className="flex h-12 items-center gap-3 px-2.5">
        {/* At rest the orb holds still: one ambient loop per region is enough, and the scene has it. */}
        <VoiceOrb key={dark ? 'dusk' : 'day'} state="idle" shape="drop" grid={16} scale={2} fps={0} label="Ready" />
        <span className="label-px text-ink-muted">Ready</span>
      </div>
    );
  }

  return (
    <div className={cn('px-shadow relative inline-block', className)}>
      <div className="px-frame-lg relative">{body}</div>
      <Tail />
    </div>
  );
}
