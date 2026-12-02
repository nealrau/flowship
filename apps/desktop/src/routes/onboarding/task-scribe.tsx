/*
 * The Scribe task: dictate a message to Ashlee and see Smart mode spell her
 * name from context (Ashlee, not Ashley). The result says honestly where the
 * spelling came from: names from context, the dictionary, or, in the browser
 * preview, the sample pipeline.
 */
import { Field, Textarea } from '@ui/components/input';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { useOnboarding } from './context';
import { Card, IconLine, SimulatedNote } from './kit';
import { HeardAndTyped } from './step-practice';
import { TalkControls } from './talk-controls';
import { effectivePushKey, pushKeyWords } from './steps';

export function ScribeTask() {
  const { memory, remember, settings, platform, native } = useOnboarding();
  const { entry, text } = memory.scribe;
  const words = pushKeyWords(effectivePushKey(settings, platform));
  const smartOff = settings?.smartMode === false;
  const spelled = entry ? /\bAshlee\b/.test(entry.text) : false;
  const fromContext = entry?.edits.includes('names from context') ?? false;
  const fromDictionary = entry?.edits.includes('dictionary') ?? false;

  let verdict = null;
  if (entry) {
    if (spelled && fromContext) {
      verdict = <IconLine icon="check">Smart mode spelled it Ashlee, the way her name is written here, not Ashley.</IconLine>;
    } else if (spelled && !native) {
      verdict = (
        <IconLine icon="check">
          Spelled Ashlee, not Ashley. Here the spelling comes from the preview's sample dictionary. In the app, Smart mode reads the names around
          your cursor, like the To line in Mail, and spells them the way they are written there.
        </IconLine>
      );
    } else if (spelled) {
      verdict = <IconLine icon="check">Spelled Ashlee, not Ashley{fromDictionary ? ', from your dictionary' : ''}.</IconLine>;
    } else if (smartOff) {
      verdict = <IconLine icon="info">Smart mode is off in Settings, so names come out the way they sound.</IconLine>;
    } else {
      verdict = <IconLine icon="info">Say her name to see Smart mode at work: it writes Ashlee, the way the To line spells it.</IconLine>;
    }
  }

  return (
    <div className="flex flex-col gap-4">
      <p className="text-[14px] leading-5 text-ink">
        Write to Ashlee. Click into the message, hold {words}, and say something like{' '}
        <q className="font-semibold">Hey Ashlee, can we move the sync to three, actually four?</q>
      </p>
      <Card lg className="flex flex-col gap-4 p-5">
        <dl className="flex flex-wrap items-baseline gap-x-6 gap-y-2">
          <div className="flex items-baseline gap-3">
            <dt className="font-pixel text-px-1 text-ink-muted">To</dt>
            <dd className="flex items-center gap-2 text-[14px] leading-5 text-ink">
              <PixelIcon name="user" className="self-center text-ink-muted" />
              Ashlee Park
            </dd>
          </div>
          <div className="flex items-baseline gap-3">
            <dt className="font-pixel text-px-1 text-ink-muted">Subject</dt>
            <dd className="text-[14px] leading-5 text-ink">Thursday sync</dd>
          </div>
        </dl>
        <Field label="Message to Ashlee">
          <Textarea rows={2} value={text} onChange={(event) => remember('scribe', { text: event.target.value })} placeholder={`Hold ${words} and talk.`} />
        </Field>
        <TalkControls />
      </Card>
      {entry && (
        <div className="flex flex-col gap-3">
          {verdict}
          <HeardAndTyped entry={entry} />
        </div>
      )}
      <SimulatedNote>The sample sentence stands in for your voice, and the message goes nowhere.</SimulatedNote>
    </div>
  );
}
