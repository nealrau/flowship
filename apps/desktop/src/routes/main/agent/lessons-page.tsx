/*
 * Agent > Lessons: start one from here (docs/lessons.md). The lesson itself
 * plays in its own window; saying "teach me ..." to Flow does the same.
 */
import { useId, useState, type FormEvent } from 'react';
import { bridge } from '@/bridge';
import { Button } from '@ui/components/button';
import { Field, Input } from '@ui/components/input';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { LinkButton, MarkNote, Note } from '../kit';
import { useMain } from '../context';
import { FLOW } from './flow';
import { ScreenHeading } from './panel';

const EXAMPLES = ['What polyatomic ions are', 'The Pythagorean theorem', 'How a solar eclipse happens', 'What started the French Revolution'];

export function LessonsPage() {
  const headingId = useId();
  const { settings, updateSettings } = useMain();
  const [topic, setTopic] = useState('');
  const [error, setError] = useState<string | null>(null);
  const on = settings?.abilities?.lessons ?? true;
  const start = (text: string) => {
    const t = text.trim();
    if (!t) return;
    setError(null);
    bridge.lesson
      .start(t)
      .then(() => setTopic(''))
      .catch((e: unknown) => setError(e instanceof Error ? e.message : String(e)));
  };
  return (
    <>
      <ScreenHeading id={headingId} title="Lessons." rest={`${FLOW} teaches you.`} />
      <form
        aria-labelledby={headingId}
        className="flex flex-col gap-3"
        onSubmit={(event: FormEvent) => {
          event.preventDefault();
          start(topic);
        }}
      >
        <Field label="What do you want to learn?">
          <div className="flex items-center gap-3">
            <Input value={topic} onChange={(e) => setTopic(e.target.value)} placeholder={EXAMPLES[0]} autoComplete="off" wrapperClassName="h-10" className="text-[15px]" />
            <Button type="submit" variant="primary" size="lg" icon={<PixelIcon name="edit" />} disabled={!topic.trim()}>
              Start
            </Button>
          </div>
        </Field>
      </form>
      {error && <MarkNote>{error}</MarkNote>}
      <ul className="flex flex-col gap-1.5 pt-1">
        {EXAMPLES.map((e) => (
          <li key={e} className="text-[14px] leading-6">
            <LinkButton onClick={() => start(e)}>{e}</LinkButton>
          </li>
        ))}
      </ul>
      <p className="max-w-[62ch] pt-2 text-[14px] leading-6 text-ink-muted">
        A lesson opens in its own window. {FLOW} talks while it writes, draws and builds models you can turn. Type or talk at any moment to ask something. You can also just say &ldquo;Hey Flow, teach me&rdquo; and a subject.
      </p>
      {!on && (
        <Note icon="info">
          Saying it is off. <LinkButton onClick={() => settings && void updateSettings({ abilities: { ...settings.abilities, lessons: true } })}>Turn it on</LinkButton>
        </Note>
      )}
    </>
  );
}
