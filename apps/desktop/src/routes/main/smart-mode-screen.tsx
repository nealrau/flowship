/*
 * Smart mode, in three pages that each fit the window: the two switches,
 * two before-and-after examples, and a style per kind of app with a live
 * preview of what the style does to a sentence.
 */
import { useId, useLayoutEffect, useRef, useState, type ReactNode, type RefObject } from 'react';
import { Button } from '@ui/components/button';
import { Select, type SelectOption } from '@ui/components/input';
import { Switch } from '@ui/components/switch';
import { FrameLayer } from '@ui/components/pixel';
import { PixelIcon, type IconName } from '@ui/icons/PixelIcon';
import type { AppCategory, StyleTone } from '@/bridge/types';
import { useMain } from './context';
import { applyTone } from './format';
import { Panel, Rule, Screen, ScreenHeader, SettingRow } from './kit';
import { PagePanel, PageTabs, Pager, useFitCount, usePaging } from './pages';
import { pagesOf } from './routes';
import { RunsWhere } from './runs-where';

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
    said: 'ok so um I need like a packing list for a three day hike, it’s gonna rain, oh and we’re cooking our own food',
    before: {
      label: 'Without Prompt Mode',
      text: 'OK, so I need a packing list for a three-day hike. It’s going to rain. Oh, and we’re cooking our own food.',
    },
    after: {
      label: 'With Prompt Mode',
      text: 'Write a packing list for a three-day hike.\nConditions:\n- Rain is expected.\n- We will cook our own food.',
    },
  },
];

function ExampleCard({ example }: { example: Example }) {
  const headingId = useId();
  return (
    <article aria-labelledby={headingId} className="relative isolate flex min-w-0 flex-col gap-2.5 p-3.5">
      <FrameLayer lg />
      <div className="flex flex-wrap items-baseline gap-x-3 gap-y-1">
        <h2 id={headingId} className="font-display text-disp-1 text-ink">
          {example.title}
        </h2>
        <p className="flex items-center gap-2 text-[13px] leading-5 text-ink-muted">
          <PixelIcon name={example.icon} className="shrink-0" />
          {example.where}
        </p>
      </div>
      <dl className="flex flex-col gap-2 text-[14px] leading-5">
        <div className="flex flex-col gap-1">
          <dt className="font-pixel text-px-1 text-ink-muted">You say</dt>
          <dd className="text-[13px] text-ink-muted">“{example.said}”</dd>
        </div>
        <div className="flex flex-col gap-1">
          <dt className="font-pixel text-px-1 text-ink-muted">{example.before.label}</dt>
          <dd className="text-[13px] text-ink-muted">{example.before.text}</dd>
        </div>
        <div className="relative isolate flex flex-col gap-1 px-3 py-1.5">
          <FrameLayer className="[--frame-fill:var(--paper-sunken)] [--frame-color:var(--rule)]" />
          <dt className="font-pixel text-px-1 text-ink">{example.after.label}</dt>
          <dd className="whitespace-pre-wrap text-ink">{example.after.text}</dd>
        </div>
      </dl>
    </article>
  );
}

/** True while the element is at least `min` px wide. */
function useWiderThan(ref: RefObject<HTMLElement | null>, min: number): boolean {
  const [wide, setWide] = useState(true);
  useLayoutEffect(() => {
    const node = ref.current;
    if (!node) return;
    const measure = () => setWide(node.getBoundingClientRect().width >= min);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    return () => observer.disconnect();
  }, [ref, min]);
  return wide;
}

/** Both examples side by side when there is room; one at a time, with a pager, when not. */
function Examples() {
  const boxRef = useRef<HTMLDivElement | null>(null);
  const wide = useWiderThan(boxRef, 600);
  const paging = usePaging(EXAMPLES, wide ? 2 : 1, wide);
  return (
    <div ref={boxRef} className="flex flex-col gap-2">
      <div className={wide ? 'grid grid-cols-2 items-start gap-4' : 'flex flex-col'}>
        {paging.items.map((example) => (
          <ExampleCard key={example.title} example={example} />
        ))}
      </div>
      <Pager page={paging.page} pageCount={paging.pageCount} onPage={paging.setPage} label="Examples" />
    </div>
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
  const base = useId();
  return (
    <div className="flex flex-col gap-2 py-2">
      <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1">
        <p className="min-w-[10rem] flex-1 text-[13px] leading-5">
          <label id={`${base}l`} htmlFor={`${base}c`} className={disabled ? 'mr-2 font-pixel text-px-1 text-ink-faint' : 'mr-2 cursor-pointer font-pixel text-px-1 text-ink'}>
            {category.label}
          </label>
          <span id={`${base}d`} className="text-ink-muted">
            {category.apps}
          </span>
        </p>
        <Select<StyleTone>
          id={`${base}c`}
          aria-labelledby={`${base}l`}
          aria-describedby={`${base}d ${base}p`}
          options={TONES}
          value={tone}
          disabled={disabled}
          onValueChange={onChange}
          className="w-40"
        />
      </div>
      <p id={`${base}p`} aria-live="polite" className="relative isolate px-3 py-1 text-[14px] leading-5">
        <FrameLayer className="[--frame-fill:var(--paper-sunken)] [--frame-color:var(--rule)]" />
        <span className="sr-only">Preview: </span>
        <span className={disabled ? 'text-ink-faint' : 'text-ink'}>{preview}</span>
        <span className="text-ink-muted"> {TONE_NOTE[tone]}</span>
      </p>
    </div>
  );
}

/** One category: name and apps, the picker, and a one-line preview. */
const STYLE_ROW = 84;

function Styles({ smart }: { smart: boolean }) {
  const { settings, updateSettings } = useMain();
  const styles = settings?.styles;
  const listRef = useRef<HTMLUListElement | null>(null);
  // The pager stays on the page too.
  const fit = useFitCount(listRef, { row: STYLE_ROW, reserve: 70, min: 1, max: CATEGORIES.length });
  const paging = usePaging(CATEGORIES, fit);
  return (
    <div className="flex flex-col gap-3">
      {smart ? (
        <p className="text-[14px] leading-5 text-ink-muted">
          Styles change only capitals and punctuation, never your words. Code editors, terminals, and AI chats get no style.
        </p>
      ) : (
        <div className="flex flex-wrap items-center gap-3">
          <p className="text-[14px] leading-5 text-ink">Styles need Smart mode.</p>
          <Button size="sm" disabled={!settings} onClick={() => void updateSettings({ smartMode: true })}>
            Turn on Smart mode
          </Button>
        </div>
      )}
      <Panel tone="quiet" className="px-4 py-0.5">
        <ul ref={listRef} className="flex flex-col">
          {paging.items.map((category, i) => (
            <li key={category.id}>
              {i > 0 && <Rule />}
              <StyleRow
                category={category}
                tone={styles?.[category.id] ?? 'casual'}
                disabled={!settings || !smart}
                onChange={(tone) => {
                  if (styles) void updateSettings({ styles: { ...styles, [category.id]: tone } });
                }}
              />
            </li>
          ))}
        </ul>
      </Panel>
      <Pager page={paging.page} pageCount={paging.pageCount} onPage={paging.setPage} label="Styles" />
    </div>
  );
}

/* ------------------------------------------------------------ switches */

function Switches({ smart, prompt }: { smart: boolean; prompt: boolean }) {
  const { settings, updateSettings } = useMain();
  return (
    <Panel tone="quiet" className="px-4 py-1">
      <SettingRow label="Smart mode" description="Names spelled the way they appear on screen, a style for each kind of app, and Prompt Mode.">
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
            ? 'In ChatGPT, Claude, Codex, Claude Code, Gemini, Perplexity, Copilot and other AI chats, a rambling request becomes a clear prompt, shaped for the kind of request and for that assistant.'
            : 'Needs Smart mode.'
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
  );
}

/* ------------------------------------------------------------ screen */

const PAGE_TITLE: Record<string, string> = { switches: 'Smart mode', examples: 'What it does', styles: 'Styles' };

export function SmartModeScreen({ page }: { page?: string } = {}) {
  const { settings } = useMain();
  const smart = settings?.smartMode ?? true;
  const prompt = settings?.promptMode ?? true;
  const pages = pagesOf('smart');
  const current = pages.some((p) => p.id === page) ? (page as string) : 'switches';

  return (
    <Screen>
      <ScreenHeader title={PAGE_TITLE[current] ?? 'Smart mode'} marker={<RunsWhere where="local" />} className="pb-3" />
      <div data-page-root className="flex flex-col gap-4">
        <PageTabs view="smart" pages={pages} current={current} label="Smart mode pages" idBase="smart" />
        <PagePanel idBase="smart" page={current}>
          {current === 'switches' && <Switches smart={smart} prompt={prompt} />}
          {current === 'examples' && <Examples />}
          {current === 'styles' && <Styles smart={smart} />}
        </PagePanel>
      </div>
    </Screen>
  );
}
