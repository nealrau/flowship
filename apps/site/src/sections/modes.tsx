/*
 * The three modes as tabs: Scribe, Agent, Code.
 *
 * Interaction from "Feature Tab Switcher" (Feature 11) by Mohammad Shehadeh
 * on 21st.dev (https://21st.dev/@mohammadshehadeh/components/feature-11,
 * MIT, from Hirael): a short header, a tab list where each tab carries a
 * title and a one-line summary, a panel that previews the feature, and arrow
 * keys that move between tabs with the panel following. Changed: Radix Tabs
 * and lucide icons are replaced by a hand-written WAI-ARIA tab set (roving
 * tabindex, arrow keys, Home and End, deep links with #scribe, #agent,
 * #code), the tabs sit in a row above full-width panels so the Scribe demo
 * has room, each tab and panel heading shows its mode's pixel icon with the
 * mode's accent, and every surface is a stepped pixel frame.
 */
import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import type { IconName } from '@ui/icons/icons';
import { cn } from '@ui/lib/utils';
import { brand } from '@site/brand';
import { useSound } from '@site/lib/sound';
import { WindowScene } from '@site/components/framed-scene';
import { MODE_ACCENT, ModeIcon, type ModeId } from '@site/components/mode-icon';
import { RunsMarker, type Runs } from '@site/components/runs-marker';
import { Desk, Window } from '@site/components/desk';
import { Deco } from '@site/components/deco';
import { Typed, Typing, useSegmentStarted, useTypingDone } from '@site/components/typing';
import { Icon } from '@site/components/icon';
import { ScribeDemo } from '@site/components/scribe-demo';
import { SmartModeExamples } from '@site/components/smart-mode';

const MODES: { id: ModeId; title: string; summary: string; runs: Runs }[] = [
  { id: 'scribe', title: 'Scribe', summary: 'Talk, and clean text lands at your cursor.', runs: 'local' },
  { id: 'agent', title: 'Agent', summary: `${brand.assistantName} does light work on your Mac.`, runs: 'local' },
  { id: 'code', title: 'Code', summary: 'A coding terminal on your own API key.', runs: 'cloud' },
];

/** Each panel's desk measures itself again in the commit that shows it. */
interface PanelProps {
  active: boolean;
}

const isMode = (v: string): v is ModeId => MODES.some((m) => m.id === v);

/* ------------------------------------------------------------------ shared */

/** The panel's heading with its mode's icon hanging beside it, centered on the first 48 px line. */
function PanelHeading({ mode, title, rest }: { mode: ModeId; title: string; rest: string }) {
  return (
    <h3 className="h-disp-2 flex items-start gap-3 text-ink">
      <ModeIcon id={mode} size={32} className="mt-2" />
      <span>
        {title} <span className="text-ink-muted">{rest}</span>
      </span>
    </h3>
  );
}

function FeatureList({ items }: { items: { icon: IconName; title: string; body: string }[] }) {
  return (
    <ul className="grid gap-4 sm:grid-cols-2">
      {items.map((item) => (
        <li key={item.title} className="grid grid-cols-[16px_1fr] gap-x-3 gap-y-1">
          <span className="pt-0.5 text-ink">
            <Icon name={item.icon} />
          </span>
          <span className="label-px pt-0.5 text-ink">{item.title}</span>
          <span className="col-start-2 text-[16px] leading-6 text-ink-muted">{item.body}</span>
        </li>
      ))}
    </ul>
  );
}

/** Blocks that appear once typing ends: each drops in 100 ms after the last (at most five). Space is held before. */
function AfterTyping({ children, index }: { children: ReactNode; index: number }) {
  const done = useTypingDone();
  return (
    <div className={done ? 'site-drop-in' : 'invisible'} style={done ? { animationDelay: `${Math.min(index, 4) * 100}ms` } : undefined}>
      {children}
    </div>
  );
}

/* ------------------------------------------------------------------ Scribe */

function ScribePanel({ active }: PanelProps) {
  return (
    <div className="grid gap-14">
      <div className="grid items-start gap-8 lg:grid-cols-2 lg:gap-12">
        <div className="grid gap-6">
          <PanelHeading mode="scribe" title="Scribe" rest="writes down what you say." />
          <p className="prose-body text-ink">
            Hold <kbd className="label-px px-frame px-1.5 py-0.5 align-[1px]">fn</kbd>, talk, and let go. Your words appear in whatever app has
            the cursor, already cleaned up: fillers dropped, punctuation in place, spoken lists turned into lists, and corrections like “at
            three, actually four” resolved to “four”.
          </p>
        </div>
        <FeatureList
          items={[
            { icon: 'dictionary', title: 'Personal dictionary', body: 'Names, jargon, and spellings you teach it once.' },
            { icon: 'snippet', title: 'Voice snippets', body: 'Say a short cue and get a saved block of text.' },
            { icon: 'app-window', title: 'Styles per app', body: 'Casual in chat, careful in email.' },
            { icon: 'file-diff', title: 'Voice edits', body: 'Select text and say how to change it.' },
            { icon: 'language', title: 'Multiple languages', body: 'Dictate in more than one language.' },
            { icon: 'history', title: 'Searchable history', body: 'Everything you dictated, kept on your Mac.' },
          ]}
        />
      </div>

      <Desk label="Scribe windows" active={active}>
        <Window id="scribe-scene" title="logbook.png" at={{ x: 0, y: 0, w: 514 }} launcherIcon="file">
          <WindowScene id="scribe" />
        </Window>
        <Window id="scribe-demo" title="Hold to talk" at={{ x: 'right', y: 96, w: 672 }} launcherIcon="mic" bodyClassName="p-4 sm:p-6">
          <ScribeDemo />
        </Window>
      </Desk>

      <div className="grid gap-6">
        <div className="grid max-w-3xl gap-4">
          <h4 className="h-disp-2 text-ink">
            Smart mode <span className="text-ink-muted">knows where you are typing.</span>
          </h4>
          <p className="prose-body text-ink">
            {brand.assistantName}, the assistant inside {brand.name}, looks at the app you are typing in. It spells names the way they appear
            on screen, matches the app’s style, and switches to Prompt Mode in AI chat apps. One switch in Settings turns it on or off, and the
            context it reads stays on your Mac.
          </p>
        </div>
        <SmartModeExamples />
      </div>
    </div>
  );
}

/* ------------------------------------------------------------------ Agent */

const PLAN_STEPS: { text: string; note: string; ask?: boolean }[] = [
  { text: 'Open Calendar', note: 'Runs' },
  { text: 'Move 6 PDFs from Downloads to Documents', note: 'Approved folders' },
  { text: 'Delete 4 empty folders in Downloads', note: 'Asks first: deletes', ask: true },
];

function PlanBody() {
  return (
    <Typing
      segments={[{ text: '“Tidy my Downloads, put the PDFs in Documents, and open the calendar.”', cps: 30 }]}
      className="grid gap-4 p-4"
    >
      <p className="text-[16px] leading-6 text-ink">
        <span className="label-px text-ink-muted">You: </span>
        <Typed i={0} caret="bar" />
      </p>
      <ol className="grid gap-2" aria-label={`${brand.assistantName}’s plan, three steps`}>
        {PLAN_STEPS.map((step, i) => (
          <li key={step.text}>
            <AfterTyping index={i}>
              <span className="px-frame px-well flex flex-wrap items-center gap-x-3 gap-y-1 px-3 py-2">
                <span className="label-px text-ink-muted">{i + 1}</span>
                <span className="min-w-0 flex-1 text-[16px] leading-6 text-ink">{step.text}</span>
                <span className={cn('label-px px-1.5 py-1', step.ask ? 'px-mark' : 'text-ink-muted')}>{step.note}</span>
              </span>
            </AfterTyping>
          </li>
        ))}
      </ol>
      <AfterTyping index={3}>
        <div aria-hidden="true" className="flex flex-wrap gap-3">
          <span className="px-frame px-btn px-btn--primary px-btn--sm cursor-default">Run plan</span>
          <span className="px-frame px-btn px-btn--secondary px-btn--sm cursor-default">Cancel</span>
        </div>
      </AfterTyping>
    </Typing>
  );
}

function AgentPanel({ active }: PanelProps) {
  return (
    <div className="grid gap-14">
      <div className="grid items-start gap-8 lg:grid-cols-2 lg:gap-12">
        <div className="grid gap-6">
          <PanelHeading mode="agent" title="Agent" rest="does light work on your Mac." />
          <p className="prose-body text-ink">
            Ask {brand.assistantName} by voice or text to open apps and sites, run your Shortcuts, find a setting, or tidy files in folders you
            approve. {brand.assistantName} always shows its plan first, and it asks before anything that installs, deletes, sends, spends, or
            changes settings.
          </p>
          <p className="prose-body text-ink-muted">
            Agent runs on the device with Apple Intelligence, so it needs Apple Intelligence turned on. It works with networking off.
          </p>
        </div>
        <FeatureList
          items={[
            { icon: 'app-window', title: 'Apps and sites', body: 'Open what you need without hunting for it.' },
            { icon: 'shell', title: 'Shortcuts', body: 'Run the Shortcuts you already made.' },
            { icon: 'settings', title: 'Settings', body: 'Find the right pane and switch.' },
            { icon: 'folder', title: 'Files', body: 'Tidy files, only in folders you approve.' },
          ]}
        />
      </div>
      <Desk label="Agent windows" active={active}>
        <Window id="agent-scene" title="deckhand.png" at={{ x: 0, y: 0, w: 514 }} launcherIcon="file">
          <WindowScene id="agent" />
        </Window>
        <Window id="agent-plan" title={`${brand.assistantName}’s plan`} at={{ x: 'right', y: 120, w: 520 }} launcherIcon="check">
          <PlanBody />
        </Window>
      </Desk>
    </div>
  );
}

/* ------------------------------------------------------------------ Code */

const TASK: { label: string; text: string }[] = [
  { label: 'Goal', text: 'Add a dark mode switch to the settings page.' },
  { label: 'Context', text: 'React app in ~/notes. Theme colors live in src/theme.css.' },
  { label: 'Constraints', text: 'No new packages.' },
  { label: 'Done when', text: 'The choice survives a reload.' },
];

const TERMINAL = [
  { text: '“the settings page needs a dark mode switch, no new packages, and it should remember the choice”', cps: 30 },
  ...TASK.map((t) => ({ text: t.text, cps: 50 })),
];

function TaskRow({ i, label }: { i: number; label: string }) {
  const started = useSegmentStarted(i);
  return (
    <>
      <dt className={cn('text-ink-muted', !started && 'invisible')}>{label}</dt>
      <dd className="text-ink">
        <Typed i={i} />
      </dd>
    </>
  );
}

function TerminalBody() {
  return (
    <Typing segments={TERMINAL} className="label-px grid gap-4 bg-paper-sunken p-4 leading-6 [&_*]:leading-6">
      <p className="whitespace-normal text-ink">
        <span className="text-ink-muted">you said </span>
        <Typed i={0} />
      </p>
      <dl className="grid gap-x-4 gap-y-1 sm:grid-cols-[8.5rem_1fr]">
        {TASK.map((t, k) => (
          <TaskRow key={t.label} i={k + 1} label={t.label} />
        ))}
      </dl>
      <AfterTyping index={0}>
        <p className="text-ink">edit src/settings.tsx</p>
        <pre className="whitespace-pre-wrap break-all">
          <span className="block bg-paper text-ink-muted line-through decoration-1">{'- <Toggle label="Dark mode" disabled />'}</span>
          <span className="block bg-paper-raised text-ink">{'+ <Toggle label="Dark mode" checked={dark}'}</span>
          <span className="block bg-paper-raised text-ink">{'+   onChange={setDark} />'}</span>
        </pre>
      </AfterTyping>
      <AfterTyping index={1}>
        <p className="flex flex-wrap items-center gap-x-3 gap-y-2 text-ink">
          <span>run npm test?</span>
          <span aria-hidden="true" className="px-frame px-btn px-btn--secondary px-btn--sm cursor-default">
            Allow once
          </span>
          <span aria-hidden="true" className="px-frame px-btn px-btn--secondary px-btn--sm cursor-default">
            Deny
          </span>
        </p>
      </AfterTyping>
    </Typing>
  );
}

function CodePanel({ active }: PanelProps) {
  return (
    <div className="grid gap-14">
      <div className="grid items-start gap-8 lg:grid-cols-2 lg:gap-12">
        <div className="grid gap-6">
          <PanelHeading mode="code" title="Code" rest="runs on the API key you already have." />
          <p className="prose-body text-ink">
            A coding terminal that works with Anthropic first, plus OpenAI-compatible providers. Keys live in the macOS Keychain. Code reads
            and edits files only in a folder you choose, runs commands only with your permission, and shows every change as a diff.
          </p>
        </div>
        <div className="grid gap-6">
          <p className="prose-body text-ink">
            Talk through an idea and Scribe turns it into a structured task: goal, context, constraints, and done when.
          </p>
          <p className="prose-body text-ink-muted">Code talks to your provider over the network. It is the one mode that does.</p>
        </div>
      </div>
      <Desk label="Code windows" active={active}>
        <Window id="code-scene" title="chartroom.png" at={{ x: 0, y: 0, w: 514 }} launcherIcon="file">
          <WindowScene id="code" />
        </Window>
        <Window id="code-terminal" title="Code: ~/notes" at={{ x: 'right', y: 88, w: 608 }} launcherIcon="terminal">
          <TerminalBody />
        </Window>
      </Desk>
    </div>
  );
}

/* ------------------------------------------------------------------ tabs */

const PANELS: Record<ModeId, (props: PanelProps) => ReactNode> = { scribe: ScribePanel, agent: AgentPanel, code: CodePanel };

export function Modes() {
  const [selected, setSelected] = useState<ModeId>('scribe');
  const tabRefs = useRef<Record<ModeId, HTMLButtonElement | null>>({ scribe: null, agent: null, code: null });
  const scrollOnSelect = useRef(false);
  const { play } = useSound();

  const select = (id: ModeId, opts: { focus?: boolean; sound?: boolean } = {}) => {
    if (opts.focus) tabRefs.current[id]?.focus();
    if (id === selected) return;
    if (opts.sound !== false) play('open');
    setSelected(id);
  };

  // Deep links: #scribe, #agent, and #code open their tab and scroll to it.
  useEffect(() => {
    const fromHash = () => {
      const id = window.location.hash.slice(1);
      if (isMode(id)) {
        scrollOnSelect.current = true;
        setSelected(id);
      }
    };
    fromHash();
    window.addEventListener('hashchange', fromHash);
    return () => window.removeEventListener('hashchange', fromHash);
  }, []);

  useEffect(() => {
    if (!scrollOnSelect.current) return;
    scrollOnSelect.current = false;
    document.getElementById(selected)?.scrollIntoView({ block: 'start' });
  }, [selected]);

  const onKeyDown = (e: KeyboardEvent<HTMLButtonElement>, index: number) => {
    const last = MODES.length - 1;
    let next = -1;
    if (e.key === 'ArrowRight' || e.key === 'ArrowDown') next = index === last ? 0 : index + 1;
    else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') next = index === 0 ? last : index - 1;
    else if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = last;
    if (next < 0) return;
    e.preventDefault();
    const mode = MODES[next];
    if (mode) select(mode.id, { focus: true });
  };

  return (
    <section id="modes" aria-labelledby="modes-title" className="relative bg-paper py-20 sm:py-28">
      {/* Where the hero's sea dissolves into the page: a buoy in the left margin and the paper boat on the right. */}
      <Deco name="buoy" depth={0.03} className="top-12 xl:block xl:right-[calc(50%+576px)]" />
      <Deco name="paperBoat" depth={0.03} className="right-[5%] top-14 sm:block xl:left-[calc(50%+576px)] xl:right-auto xl:top-16" />
      <div className="relative mx-auto grid max-w-6xl gap-10 px-4 sm:px-6 md:gap-14">
        {/* Beside the heading, in the space its column leaves on the right: gulls high, the speech bubble lower. */}
        <Deco name="gulls" depth={0.05} className="right-[12%] top-0 lg:block" />
        <Deco name="bubble" depth={0.02} className="right-6 top-[120px] lg:block" />
        <div className="grid max-w-2xl gap-4">
          <h2 id="modes-title" className="h-disp-2 text-ink">
            Three modes. <span className="text-ink-muted">One small app.</span>
          </h2>
          <p className="prose-body text-ink">
            Scribe writes for you anywhere you can type. Agent handles small chores on your Mac. Code is a terminal for programming with an API
            key you already have.
          </p>
        </div>

        <div className="grid gap-8">
          <div role="tablist" aria-label="Modes" aria-orientation="horizontal" className="grid grid-cols-3 gap-2 sm:gap-4">
            {MODES.map((mode, i) => {
              const active = mode.id === selected;
              return (
                <span key={mode.id} className={cn('px-btn-wrap', active && 'px-btn-wrap--shadow')}>
                  <button
                    ref={(el) => {
                      tabRefs.current[mode.id] = el;
                    }}
                    type="button"
                    role="tab"
                    id={`tab-${mode.id}`}
                    aria-selected={active}
                    aria-controls={mode.id}
                    tabIndex={active ? 0 : -1}
                    onClick={() => select(mode.id)}
                    onKeyDown={(e) => onKeyDown(e, i)}
                    className={cn(
                      'site-raise px-frame flex w-full flex-col items-start gap-2 p-3 text-left sm:gap-3 sm:p-4',
                      active ? '[--frame-fill:var(--paper-raised)]' : '[--frame-color:var(--rule)] [--frame-fill:var(--paper)] hover:[--frame-fill:var(--paper-sunken)]',
                      'focus-visible:outline-none',
                    )}
                  >
                    <span className="flex flex-col items-start gap-2 sm:flex-row sm:items-center sm:gap-3">
                      <ModeIcon id={mode.id} size={32} />
                      <span className="flex items-center gap-2">
                        <span className="h-disp-1 text-ink">{mode.title}</span>
                        <RunsMarker runs={mode.runs} />
                      </span>
                    </span>
                    <span className="hidden text-[16px] leading-6 text-ink-muted md:block">{mode.summary}</span>
                    <span
                      aria-hidden="true"
                      className={cn('block h-1 w-8', active ? MODE_ACCENT[mode.id].bar : 'bg-transparent')}
                    />
                  </button>
                </span>
              );
            })}
          </div>

          {MODES.map((mode) => {
            const Panel = PANELS[mode.id];
            return (
              <div
                key={mode.id}
                role="tabpanel"
                id={mode.id}
                aria-labelledby={`tab-${mode.id}`}
                hidden={mode.id !== selected}
                tabIndex={0}
                className="scroll-mt-24 focus-visible:outline-offset-8"
              >
                <Panel active={mode.id === selected} />
              </div>
            );
          })}
        </div>
      </div>
    </section>
  );
}
