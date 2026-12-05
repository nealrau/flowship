/*
 * Gallery: the dictation popup's pixel in and pixel out
 * (components/popup-motion.tsx). Each stage is the bubble window's own size,
 * 380 by 140, with the bubble where the window puts it, so you can see that
 * only the content moves. "Play again" plays the leave, waits, then the enter.
 * The film strip holds each frame still.
 */
import { useEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode } from 'react';
import { createSimulatedLevel } from '@ui/lib/simulated-level';
import { cn } from '@ui/lib/utils';
import { SpeechBubble } from '@/components/speech-bubble';
import {
  POPUP_CLASS,
  POPUP_ENTER_FRAMES,
  POPUP_ENTER_MS,
  POPUP_LEAVE_FRAMES,
  POPUP_LEAVE_MS,
  POPUP_RISE_PX,
  POPUP_WINDOW_HIDE_MS,
  PopupLayer,
  ensurePopupMotionStyles,
  usePopupMotion,
} from '@/components/popup-motion';
import { FRAME_MS } from '@ui/components/motion';
import type { BubbleSnapshot } from '@/bridge/types';
import { Section } from './gallery-kit';
import { MODELS as NAMES } from '@/lib/model-names';

const HIDDEN: BubbleSnapshot = { state: 'hidden' };

const STAGES: { label: string; snapshot: BubbleSnapshot }[] = [
  { label: 'listening', snapshot: { state: 'listening', elapsedMs: 2000, partial: '' } },
  { label: 'working', snapshot: { state: 'processing' } },
  { label: 'the words', snapshot: { state: 'inserted', message: 'Inserted' } },
  { label: 'an error', snapshot: { state: 'error', message: 'Microphone is busy in another app.' } },
  {
    label: 'not downloaded yet',
    snapshot: { state: 'error', message: `${NAMES.sounder.name} is not downloaded yet.`, action: { kind: 'download', label: 'Download', modelId: 'parakeet-tdt-0.6b-v2' } },
  },
  {
    label: 'heard request with Stop',
    snapshot: { state: 'error', message: 'Flow heard: "book the usual table". It starts in a few seconds.', action: { kind: 'stop-heard', label: 'Stop' } },
  },
];

/** Pause between the end of the leave and the next enter in "Play again". */
const REPLAY_GAP_MS = 400;

function Stage({ label, children, note }: { label: string; children: ReactNode; note?: string }) {
  return (
    <figure className="flex flex-col items-start gap-2">
      <div className="relative h-[140px] w-[380px] border border-dashed border-rule bg-paper-sunken">
        <div className="absolute inset-0 flex items-end justify-center pb-3">{children}</div>
      </div>
      <figcaption className="font-pixel text-px-1 text-ink-faint">
        {label}
        {note ? `, ${note}` : ''}
      </figcaption>
    </figure>
  );
}

function LiveStage({ label, snapshot, visible, reduced, getLevel }: { label: string; snapshot: BubbleSnapshot; visible: boolean; reduced?: boolean; getLevel: () => number }) {
  const phase = usePopupMotion(visible, { reduced });
  return (
    <Stage label={label} note={`${reduced ? 'reduced motion, ' : ''}${phase}`}>
      <PopupLayer phase={phase}>
        <SpeechBubble snapshot={phase === 'hidden' ? HIDDEN : snapshot} getLevel={getLevel} />
      </PopupLayer>
    </Stage>
  );
}

/** One frame of the enter or the leave, held still. */
function Frame({ kind, frame, snapshot }: { kind: 'enter' | 'leave'; frame: number; snapshot: BubbleSnapshot }) {
  const style: CSSProperties = { animationDelay: `-${frame * FRAME_MS + 1}ms`, animationPlayState: 'paused' };
  return (
    <Stage label={`${kind} frame ${frame + 1}`}>
      <div className={cn('-m-2 flex p-2', POPUP_CLASS[kind])} style={style}>
        <SpeechBubble snapshot={snapshot} />
      </div>
    </Stage>
  );
}

function ControlButton({ children, onClick }: { children: ReactNode; onClick: () => void }) {
  return (
    <button type="button" onClick={onClick} className="px-frame font-pixel text-px-1 px-3 py-1 text-ink hover:[--frame-fill:var(--paper-sunken)] active:translate-y-px">
      {children}
    </button>
  );
}

export function PopupMotionSection() {
  const voice = useMemo(() => createSimulatedLevel({ seed: 5 }), []);
  const [visible, setVisible] = useState(true);
  const replay = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    ensurePopupMotionStyles();
    return () => {
      if (replay.current !== null) clearTimeout(replay.current);
    };
  }, []);

  const playAgain = () => {
    if (replay.current !== null) clearTimeout(replay.current);
    setVisible(false);
    replay.current = setTimeout(() => {
      replay.current = null;
      setVisible(true);
    }, POPUP_WINDOW_HIDE_MS + REPLAY_GAP_MS);
  };

  const listening = STAGES[0]?.snapshot ?? HIDDEN;
  const download = STAGES[4]?.snapshot ?? HIDDEN;

  return (
    <Section
      id="popup-motion"
      title="Popup motion"
      note={`The dictation popup rises ${POPUP_RISE_PX} px into place while it pixels in, coarse blocks to full detail, in ${POPUP_ENTER_MS} ms. It pixels out and sinks in ${POPUP_LEAVE_MS} ms, then the window hides at ${POPUP_WINDOW_HIDE_MS} ms. Only the content moves; the dashed box is the window. With reduced motion, or the Battery profile, it appears and goes at once.`}
    >
      <div className="flex w-full flex-wrap gap-2">
        <ControlButton onClick={playAgain}>play again</ControlButton>
        <ControlButton onClick={() => setVisible(false)}>out</ControlButton>
        <ControlButton onClick={() => setVisible(true)}>in</ControlButton>
      </div>
      {STAGES.map((s) => (
        <LiveStage key={s.label} label={s.label} snapshot={s.snapshot} visible={visible} getLevel={voice.getLevel} />
      ))}
      <LiveStage label="listening" snapshot={listening} visible={visible} reduced getLevel={voice.getLevel} />
      <LiveStage label="not downloaded yet" snapshot={download} visible={visible} reduced getLevel={voice.getLevel} />
      {Array.from({ length: POPUP_ENTER_FRAMES }, (_, k) => (
        <Frame key={`enter-${k}`} kind="enter" frame={k} snapshot={download} />
      ))}
      {Array.from({ length: POPUP_LEAVE_FRAMES }, (_, k) => (
        <Frame key={`leave-${k}`} kind="leave" frame={k} snapshot={download} />
      ))}
    </Section>
  );
}
