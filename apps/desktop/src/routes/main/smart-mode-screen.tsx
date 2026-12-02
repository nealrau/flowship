/*
 * Smart mode: Flow reads which app you are typing in and adjusts. The two
 * switches, two before-and-after examples, and a style per kind of app with a
 * live preview of what the style does to a sentence.
 */
import { useId, type ReactNode } from 'react';
import { Select, type SelectOption } from '@ui/components/input';
import { Switch } from '@ui/components/switch';
import { FrameLayer } from '@ui/components/pixel';
import { PixelIcon, type IconName } from '@ui/icons/PixelIcon';
import type { AppCategory, StyleTone } from '@/bridge/types';
import { brand } from './brand';
import { useMain } from './context';
import { applyTone, deviceWord } from './format';
import { Note, Panel, Rule, Screen, ScreenHeader, Section, SettingRow } from './kit';

/* ------------------------------------------------------------ examples */

interface Example {
  title: string;
  icon: IconName;
  where: string;
  said: string;
  before: { label: string; text: ReactNode };
  after: { label: string; text: ReactNode };
}

const EXAMPLES: Example[] = [
  {
    title: 'Names from context',
    icon: 'mail',
    where: 'In Mail, replying to Ashlee',
    said: 'thanks ashley, see you thursday',
    before: { label: 'Without Smart mode', text: 'Thanks Ashley, see you Thursday.' },
    after: {
      label: 'With Smart mode',
      text: (
        <>
          Thanks <span className="underline decoration-2 underline-offset-4">Ashlee</span>, see you Thursday.
        </>
      ),
    },
  },
  {
    title: 'Prompt Mode',
    icon: 'bubble',
    where: 'In ChatGPT or Claude, a new chat',
    said: 'ok so um I need like a packing list for a three day hike, it’s gonna rain, and I don’t want to carry more than ten kilos, oh and we’re cooking our own food',
    before: {
      label: 'Without Prompt Mode',
      text: 'OK, so I need a packing list for a three-day hike. It’s going to rain, and I don’t want to carry more than 10 kilos. Oh, and we’re cooking our own food.',
    },
    after: {
      label: 'With Prompt Mode',
      text: 'Write a packing list for a three-day hike.\n\nConditions:\n- Rain is expected.\n- The pack must stay under 10 kg.\n- We will cook our own food.',
    },
  },
];

function ExampleCard({ example }: { example: Example }) {
  const headingId = useId();
  return (
    <article aria-labelledby={headingId} className="relative isolate flex flex-col gap-4 p-4">
      <FrameLayer lg />
      <div className="flex flex-col gap-1.5">
        <h3 id={headingId} className="font-display text-disp-1 text-ink">
          {example.title}
        </h3>
        <p className="flex items-center gap-2 text-[13px] leading-5 text-ink-muted">
          <PixelIcon name={example.icon} className="shrink-0" />
          {example.where}
        </p>
      </div>
      <dl className="flex flex-col gap-3 text-[14px] leading-6">
        <div className="flex flex-col gap-1">
          <dt className="font-pixel text-px-1 text-ink-muted">You say</dt>
          <dd className="text-ink-muted">“{example.said}”</dd>
        </div>
        <div className="flex flex-col gap-1">
          <dt className="font-pixel text-px-1 text-ink-muted">{example.before.label}</dt>
          <dd className="text-ink-muted">{example.before.text}</dd>
        </div>
        <div className="relative isolate flex flex-col gap-1 px-3 py-2">
          <FrameLayer className="[--frame-fill:var(--paper-sunken)] [--frame-color:var(--rule)]" />
          <dt className="font-pixel text-px-1 text-ink">{example.after.label}</dt>
          <dd className="whitespace-pre-wrap text-ink">{example.after.text}</dd>
        </div>
      </dl>
    </article>
  );
}

/* ------------------------------------------------------------ styles */

interface Category {
  id: AppCategory;
  label: string;
  apps: string;
  sample: string;
  names?: string[];
}

const CATEGORIES: Category[] = [
  { id: 'personal', label: 'Personal', apps: 'Messages, WhatsApp, Signal, Telegram, Discord', sample: 'Running late. See you at 7 with Ashlee.', names: ['Ashlee'] },
  { id: 'work', label: 'Work', apps: 'Slack and Teams', sample: 'The deck is ready. I will share it in the channel.' },
  { id: 'email', label: 'Email', apps: 'Mail, Outlook, Gmail, Superhuman', sample: 'Thanks for the notes. I will send the draft on Friday.' },
  { id: 'other', label: 'Other', apps: 'Notes, documents, browsers, and every other app', sample: 'Call the dentist. Book a time for next week.' },
];

const TONES: SelectOption<StyleTone>[] = [
  { value: 'formal', label: 'Formal' },
  { value: 'casual', label: 'Casual' },
  { value: 'very-casual', label: 'Very casual' },
  { value: 'excited', label: 'Excited' },
];

const TONE_NOTE: Record<StyleTone, string> = {
  formal: 'Capitals and punctuation, just as said.',
  casual: 'Drops the last period of a short message.',
  'very-casual': 'Also starts sentences in lowercase. Names and “I” stay.',
  excited: 'Ends on an exclamation mark.',
};

function StyleRow({ category, tone, disabled, onChange }: { category: Category; tone: StyleTone; disabled: boolean; onChange: (tone: StyleTone) => void }) {
  const preview = applyTone(category.sample, tone, category.names);
  return (
    <SettingRow
      label={category.label}
      description={category.apps}
      disabled={disabled}
      footer={
        <div className="relative isolate flex flex-col gap-1 px-3 py-2">
          <FrameLayer className="[--frame-fill:var(--paper-sunken)] [--frame-color:var(--rule)]" />
          <p aria-live="polite" className={disabled ? 'text-[14px] leading-6 text-ink-faint' : 'text-[14px] leading-6 text-ink'}>
            <span className="sr-only">Preview: </span>
            {preview}
          </p>
          <p className="text-[13px] leading-5 text-ink-muted">{TONE_NOTE[tone]}</p>
        </div>
      }
    >
      {(ids) => (
        <Select<StyleTone>
          id={ids.controlId}
          aria-labelledby={ids.labelId}
          aria-describedby={ids.descriptionId}
          options={TONES}
          value={tone}
          disabled={disabled}
          onValueChange={onChange}
          className="w-44"
        />
      )}
    </SettingRow>
  );
}

/* ------------------------------------------------------------ screen */

export function SmartModeScreen() {
  const { settings, updateSettings, system } = useMain();
  const smart = settings?.smartMode ?? true;
  const prompt = settings?.promptMode ?? true;
  const styles = settings?.styles;

  return (
    <Screen>
      <ScreenHeader title="Smart mode">
        <p>
          {brand.assistantName} notices which app you are typing in and adjusts: names spelled the way they appear on screen, a style that fits the app,
          and clear prompts in AI chats.
        </p>
        <p className="text-[13px] leading-5">The app is read on this {deviceWord(system?.platform)}. Nothing is sent anywhere.</p>
      </ScreenHeader>

      <div className="flex flex-col gap-12">
        <Panel tone="quiet" className="px-4 py-1">
          <SettingRow label="Smart mode" description="Names from context, a style for each kind of app, and Prompt Mode.">
            {(ids) => (
              <Switch
                id={ids.controlId}
                aria-labelledby={ids.labelId}
                aria-describedby={ids.descriptionId}
                checked={smart}
                disabled={!settings}
                onCheckedChange={(on) => void updateSettings({ smartMode: on })}
              />
            )}
          </SettingRow>
          <Rule />
          <SettingRow
            label="Prompt Mode"
            disabled={!smart}
            description={
              smart
                ? 'In ChatGPT, Claude, Gemini, Perplexity, Copilot and similar AI chats, in their apps or the browser, a rambling request becomes a clear prompt.'
                : 'Needs Smart mode. Turn Smart mode on to use it.'
            }
          >
            {(ids) => (
              <Switch
                id={ids.controlId}
                aria-labelledby={ids.labelId}
                aria-describedby={ids.descriptionId}
                checked={smart && prompt}
                disabled={!settings || !smart}
                onCheckedChange={(on) => void updateSettings({ promptMode: on })}
              />
            )}
          </SettingRow>
        </Panel>

        <Section title="What it does" description="The same words, said in two different places.">
          <div className="grid gap-4 @2xl:grid-cols-2">
            {EXAMPLES.map((example) => (
              <ExampleCard key={example.title} example={example} />
            ))}
          </div>
        </Section>

        <Section
          title="Styles"
          description={
            smart
              ? 'How casual each kind of app should sound. Styles change only capitals and punctuation, never your words.'
              : 'Styles are part of Smart mode. Turn it on above to use them.'
          }
        >
          <Panel tone="quiet" className="px-4 py-1">
            {CATEGORIES.map((category, i) => (
              <div key={category.id}>
                {i > 0 && <Rule />}
                <StyleRow
                  category={category}
                  tone={styles?.[category.id] ?? 'casual'}
                  disabled={!settings || !smart}
                  onChange={(tone) => {
                    if (styles) void updateSettings({ styles: { ...styles, [category.id]: tone } });
                  }}
                />
              </div>
            ))}
          </Panel>
          <Note icon="code">
            Code editors, terminals, and AI chat apps get no style, so code and prompts keep exactly the capitals and punctuation you used.
          </Note>
        </Section>
      </div>
    </Screen>
  );
}
