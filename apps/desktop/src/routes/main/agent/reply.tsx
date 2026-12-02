/*
 * What Flow says about the plan (AgentPlan.reply), in the pixel speech-bubble
 * style, with the word being spoken marked in yellow as 'speech' events
 * arrive. The reply is always on screen as text, spoken or not. Beside it: the
 * speaker toggle (speakReplies), Stop while speaking, Replay once finished.
 */
import { useEffect, useState } from 'react';
import { bridge } from '@/bridge';
import { Button } from '@ui/components/button';
import { FrameLayer } from '@ui/components/pixel';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { FLOW } from './flow';
import { splitAtRange, stopSpeaking, useSpeech, useVoiceSettings } from './speech';

// The bubble's tail, pointing left at Flow's mark. o = ink outline, f = the bubble's fill.
const TAIL = ['....o', '...of', '..off', '.offf', 'offff', '.offf', '..off', '...of', '....o'];

function Tail() {
  return (
    <svg width={5} height={9} viewBox="0 0 5 9" shapeRendering="crispEdges" aria-hidden className="absolute top-3" style={{ left: -4 }}>
      {TAIL.flatMap((row, y) =>
        [...row].map((c, x) => (c === '.' ? null : <rect key={`${x}-${y}`} x={x} y={y} width={1} height={1} style={{ fill: c === 'o' ? 'var(--ink)' : 'var(--paper)' }} />)),
      )}
    </svg>
  );
}

/** A spoken text with its current word on a mark highlight. Calm: the mark moves, nothing else does. */
export function SpokenText({ text, range }: { text: string; range?: [number, number] }) {
  const parts = splitAtRange(text, range);
  if (!parts) return <>{text}</>;
  return (
    <>
      {parts[0]}
      <span className="bg-mark text-on-mark">{parts[1]}</span>
      {parts[2]}
    </>
  );
}

export function ReplyBubble({ planId, reply }: { planId: string; reply: string }) {
  const speech = useSpeech();
  const [voice, setVoice] = useVoiceSettings();
  const mine = speech && speech.id === planId ? speech : null;
  const speaking = mine?.state === 'speaking';
  // While it is spoken, the text on screen is the text being spoken (written for listening).
  const text = speaking && mine ? mine.text : reply;

  // Say each new reply to screen readers once, not word by word.
  const [announced, setAnnounced] = useState('');
  useEffect(() => {
    setAnnounced(`${FLOW} says: ${reply}`);
  }, [reply]);

  return (
    <div className="flex items-start gap-3">
      <PixelIcon name="agent" className="mt-2.5 shrink-0 text-moss" />
      <div className="relative isolate min-w-0 flex-1 px-3 py-2">
        <FrameLayer lg className="[--frame-fill:var(--paper)]" />
        <Tail />
        <p className="text-[15px] leading-6 text-ink">
          <SpokenText text={text} range={speaking ? mine?.range : undefined} />
        </p>
      </div>
      <div className="flex shrink-0 items-center gap-1 pt-1">
        <Button
          size="icon"
          variant="ghost"
          aria-pressed={voice.speakReplies}
          aria-label="Speak replies"
          title={voice.speakReplies ? 'Spoken replies are on' : 'Spoken replies are off'}
          onClick={() => {
            const next = !voice.speakReplies;
            setVoice({ speakReplies: next });
            if (!next) stopSpeaking();
          }}
        >
          <PixelIcon name={voice.speakReplies ? 'sound-on' : 'sound-off'} />
        </Button>
        {speaking ? (
          <Button size="icon" variant="ghost" aria-label="Stop speaking" title="Stop speaking (Esc)" onClick={() => void bridge.voice.stop()}>
            <PixelIcon name="stop" />
          </Button>
        ) : (
          <Button size="icon" variant="ghost" aria-label="Say it again" title="Say it again" onClick={() => void bridge.voice.speak(reply, { id: planId })}>
            <PixelIcon name="play" />
          </Button>
        )}
      </div>
      <span aria-live="polite" className="sr-only">
        {announced}
      </span>
    </div>
  );
}
