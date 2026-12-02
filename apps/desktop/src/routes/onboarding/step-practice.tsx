/*
 * Step 5, Practice: "Hold fn, say something, let go." Success is a history
 * event: the step shows what Flow heard and what it typed. Then two more
 * moves, hands-free (double-tap) and cancel (Esc), each ticking the first
 * time it is tried. The words land in the practice field: in the app because
 * FlowShip pastes into the focused field, in the preview because this step
 * writes the simulated result there.
 */
import { useEffect, useRef } from 'react';
import type { HistoryEntry } from '@/bridge/types';
import { Field, Textarea } from '@ui/components/input';
import { Keycap } from '@ui/components/keycap';
import { useOnboarding } from './context';
import { FlowSays } from './flow-says';
import { Card, Label, PushKeycaps, SimulatedNote, Tick } from './kit';
import { TalkControls } from './talk-controls';
import { effectivePushKey, pushKeyWords } from './steps';

export function HeardAndTyped({ entry, className }: { entry: HistoryEntry; className?: string }) {
  const viaClipboard = entry.insertedVia === 'clipboard';
  return (
    <Card className={className ?? 'flex flex-col gap-3 p-4'}>
      <div className="flex flex-col gap-1">
        <Label className="text-ink-muted">I heard</Label>
        <p className="text-[14px] leading-5 text-ink-muted">{entry.raw || 'Nothing, the recording was silent.'}</p>
      </div>
      <div className="flex flex-col gap-1">
        <Label>I typed</Label>
        <p className="text-[15px] leading-6 text-ink">{entry.text}</p>
      </div>
      {entry.edits.length > 0 && <p className="text-[13px] leading-5 text-ink-muted">Cleaned up: {entry.edits.join(', ')}.</p>}
      {viaClipboard && (
        <p className="text-[13px] leading-5 text-ink">No text field had focus, so it went to the clipboard instead. Paste it anywhere.</p>
      )}
    </Card>
  );
}

export function PracticeStep() {
  const { memory, remember, settings, platform } = useOnboarding();
  const pushKey = effectivePushKey(settings, platform);
  const words = pushKeyWords(pushKey);
  const { entry, lessons, text } = memory.practice;
  const resultRef = useRef<HTMLDivElement | null>(null);
  const allDone = lessons.talk && lessons.handsFree && lessons.cancel;

  // Bring the result and the next lessons into view when the first dictation lands.
  useEffect(() => {
    if (entry) resultRef.current?.scrollIntoView({ block: 'nearest' });
  }, [entry]);

  const say = allDone
    ? [`You've got it. Hold to talk, double-tap for hands-free, esc to cancel. That's all there is.`]
    : entry
      ? ['There it is. Two more moves to try: hands-free, and cancel.']
      : ['Hold ', <PushKeycaps key="k" pushKey={pushKey} size="sm" />, `, say something, and let go. I'll type it right where your cursor is.`];

  const lessonRows = [
    {
      id: 'handsFree' as const,
      keys: (
        <span className="flex items-center gap-1">
          <PushKeycaps pushKey={pushKey} size="sm" />
          <PushKeycaps pushKey={pushKey} size="sm" />
        </span>
      ),
      title: 'Double-tap for hands-free',
      text: `Tap ${words} twice quickly, then talk as long as you like. Tap it once more to finish.`,
    },
    {
      id: 'cancel' as const,
      keys: <Keycap k="esc" size="sm" />,
      title: 'Esc to cancel',
      text: 'While I am listening, press esc and nothing is typed.',
    },
  ];

  return (
    <div className="flex flex-col gap-6">
      <FlowSays id="practice" title="Let's try it." muted="Hold, talk, let go." say={say} />

      <Card className="flex flex-col gap-4 p-5" lg>
        <Field label="Practice here">
          <Textarea
            rows={2}
            value={text}
            onChange={(event) => remember('practice', { text: event.target.value })}
            placeholder={`Click here, then hold ${words} and talk.`}
          />
        </Field>
        <TalkControls />
      </Card>

      {entry && (
        <div ref={resultRef} className="flex flex-col gap-6">
          <HeardAndTyped entry={entry} />
          <section aria-labelledby="more-moves" className="flex flex-col gap-3">
            <h2 id="more-moves" className="font-pixel text-px-1 text-ink">
              Two more moves
            </h2>
            <ul className="flex flex-col gap-3">
              {lessonRows.map((lesson) => (
                <li key={lesson.id} className="flex items-start gap-3">
                  <Tick done={lessons[lesson.id]} />
                  <span className="mt-0.5 shrink-0">{lesson.keys}</span>
                  <span className="flex min-w-0 flex-col gap-1">
                    <span className="font-pixel text-px-1 text-ink">{lesson.title}</span>
                    <span className="text-[14px] leading-5 text-ink-muted">{lesson.text}</span>
                  </span>
                </li>
              ))}
            </ul>
          </section>
        </div>
      )}

      <SimulatedNote>
        The microphone is pretend, so whatever you say, I hear the same sample sentence. In the app you will see your own words.
      </SimulatedNote>
    </div>
  );
}
