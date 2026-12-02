/*
 * TalkControls: the practice meter and the Hold button, shared by the Practice
 * step and the Scribe task. The keycap sinks while the key is held and the
 * meter shows the microphone level in `live`, the one place onboarding uses
 * vermilion, and only while the microphone is open.
 *
 * The Hold button works like the key: hold it with the pointer, or hold Space
 * or Return while it has focus. It never takes focus from a text field on
 * pointer press, so in the app the words land in the field you clicked into.
 */
import { useId, type KeyboardEvent, type PointerEvent } from 'react';
import { Button } from '@ui/components/button';
import { Waveform } from '@ui/components/waveform';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { useOnboarding } from './context';
import { PushKeycaps, TextKeycap } from './kit';
import { effectivePushKey, pushKeyWords } from './steps';

function formatElapsed(ms = 0): string {
  const s = Math.floor(ms / 1000);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
}

export function TalkControls({ className }: { className?: string }) {
  const { practice, native, platform, settings } = useOnboarding();
  const hintId = useId();
  const pushKey = effectivePushKey(settings, platform);
  const words = pushKeyWords(pushKey);
  const { snapshot } = practice;

  const status =
    snapshot.state === 'handsfree'
      ? 'Hands-free'
      : practice.recording
        ? 'Listening'
        : practice.processing
          ? 'Writing'
          : snapshot.state === 'inserted' || snapshot.state === 'copied'
            ? 'Done'
            : snapshot.state === 'cancelled'
              ? 'Cancelled'
              : 'Ready';

  const onPointerDown = (event: PointerEvent<HTMLButtonElement>) => {
    if (event.button !== 0) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    practice.down();
  };
  const onKeyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    if (event.key !== ' ' && event.key !== 'Enter') return;
    event.preventDefault();
    if (!event.repeat) practice.down();
  };
  const onKeyUp = (event: KeyboardEvent<HTMLButtonElement>) => {
    if (event.key !== ' ' && event.key !== 'Enter') return;
    event.preventDefault();
    practice.up();
  };

  return (
    <div className={className}>
      <div className="flex flex-wrap items-center gap-x-4 gap-y-3">
        <span className="flex items-center gap-3">
          <PushKeycaps pushKey={pushKey} pressed={practice.keyDown} />
          <Waveform level={practice.getLevel} active={practice.recording} barWidth={2} gap={1} className="h-6 w-24 text-live" label="Microphone level" />
          <span className="w-32 font-pixel text-px-1 whitespace-nowrap text-ink-muted" aria-hidden>
            {practice.recording ? `${status} ${formatElapsed(snapshot.elapsedMs)}` : status}
          </span>
        </span>
        <Button
          raised
          icon={<PixelIcon name="mic" />}
          demoState={practice.keyDown ? 'active' : undefined}
          aria-describedby={hintId}
          // Keep focus where it was (a text field), the way pressing the real key would.
          onMouseDown={(event) => event.preventDefault()}
          onPointerDown={onPointerDown}
          onPointerUp={() => practice.up()}
          onPointerCancel={() => practice.up()}
          onKeyDown={onKeyDown}
          onKeyUp={onKeyUp}
          onBlur={() => {
            if (practice.keyDown) practice.up();
          }}
          onContextMenu={(event) => event.preventDefault()}
        >
          {practice.keyDown ? 'Let go to finish' : 'Hold to talk'}
        </Button>
      </div>
      <p id={hintId} className="mt-3 text-[13px] leading-5 text-ink-muted">
        {native ? (
          <>Hold {words} anywhere, or hold this button with the pointer, Space, or Return.</>
        ) : (
          <>
            In this preview, hold <TextKeycap glyph="`" name="the backquote key" size="sm" /> (backquote) instead of {words}, or hold this button.
          </>
        )}
      </p>
      <p aria-live="polite" className="mt-1 text-[13px] leading-5 text-ink empty:mt-0">
        {practice.tapped ? `That was a quick tap, so nothing was typed. Keep holding while you talk.` : ''}
      </p>
    </div>
  );
}
