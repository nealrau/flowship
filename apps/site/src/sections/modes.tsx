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
 * has room, each tab shows its mode's orb shape (drop, star, cursor) in its
 * pigment, and every surface is a stepped pixel frame.
 */
import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import { VoiceOrb, type VoiceOrbShape } from '@ui/components/orb/voice-orb';
import type { IconName } from '@ui/icons/icons';
import { cn } from '@ui/lib/utils';
import { brand } from '@site/brand';
import { useSound } from '@site/lib/sound';
import { FramedScene } from '@site/components/framed-scene';
import { PxWindow } from '@site/components/px';
import { Icon } from '@site/components/icon';
import { ScribeDemo } from '@site/components/scribe-demo';
import { SmartModeExamples } from '@site/components/smart-mode';

type ModeId = 'scribe' | 'agent' | 'code';

const MODES: { id: ModeId; title: string; summary: string; shape: VoiceOrbShape }[] = [
  { id: 'scribe', title: 'Scribe', summary: 'Talk, and clean text lands at your cursor.', shape: 'drop' },
  { id: 'agent', title: 'Agent', summary: `${brand.assistantName} does light work on your Mac.`, shape: 'star' },
  { id: 'code', title: 'Code', summary: 'A coding terminal on your own API key.', shape: 'cursor' },
];

const isMode = (v: string): v is ModeId => MODES.some((m) => m.id === v);

/* ------------------------------------------------------------------ shared */

function PanelHeading({ title, rest }: { title: string; rest: string }) {
  return (
    <h3 className="h-disp-2 text-ink">
      {title} <span className="text-ink-muted">{rest}</span>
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

/* ------------------------------------------------------------------ Scribe */

function ScribePanel() {
  return (
    <div className="grid gap-14">
      <div className="grid items-start gap-8 lg:grid-cols-[514px_1fr] lg:gap-12">
        <FramedScene id="scribe" />
        <div className="grid gap-6">
          <PanelHeading title="Scribe" rest="writes down what you say." />
          <p className="prose-body text-ink">
            Hold <kbd className="label-px px-frame px-1.5 py-0.5 align-[1px]">fn</kbd>, talk, and let go. Your words appear in whatever app has
            the cursor, already cleaned up: fillers dropped, punctuation in place, spoken lists turned into lists, and corrections like “at
            three, actually four” resolved to “four”.
          </p>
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
      </div>

      <ScribeDemo />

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

function PlanMock() {
  const steps: { text: string; note: string; ask?: boolean }[] = [
    { text: 'Open Calendar', note: 'Runs' },
    { text: 'Move 6 PDFs from Downloads to Documents', note: 'Approved folders' },
    { text: 'Delete 4 empty folders in Downloads', note: 'Asks first: deletes', ask: true },
  ];
  return (
    <figure className="m-0" aria-label={`Example: ${brand.assistantName} shows a three-step plan and asks before the step that deletes.`}>
      <PxWindow title={`${brand.assistantName}’s plan`} bodyClassName="grid gap-4 p-4">
        <p className="text-[16px] leading-6 text-ink">
          <span className="label-px text-ink-muted">You: </span>
          “Tidy my Downloads, put the PDFs in Documents, and open the calendar.”
        </p>
        <ol className="grid gap-2">
          {steps.map((s, i) => (
            <li key={s.text} className="px-frame px-well flex flex-wrap items-center gap-x-3 gap-y-1 px-3 py-2">
              <span className="label-px text-ink-muted">{i + 1}</span>
              <span className="min-w-0 flex-1 text-[16px] leading-6 text-ink">{s.text}</span>
              <span className={cn('label-px px-1.5 py-1', s.ask ? 'px-mark' : 'text-ink-muted')}>{s.note}</span>
            </li>
          ))}
        </ol>
        <div aria-hidden="true" className="flex flex-wrap gap-3">
          <span className="px-frame px-btn px-btn--primary px-btn--sm cursor-default">Run plan</span>
          <span className="px-frame px-btn px-btn--secondary px-btn--sm cursor-default">Cancel</span>
        </div>
      </PxWindow>
    </figure>
  );
}

function AgentPanel() {
  return (
    <div className="grid items-start gap-8 lg:grid-cols-[514px_1fr] lg:gap-12">
      <div className="grid gap-8">
        <FramedScene id="agent" />
        <PlanMock />
      </div>
      <div className="grid gap-6">
        <PanelHeading title="Agent" rest="does light work on your Mac." />
        <p className="prose-body text-ink">
          Ask {brand.assistantName} by voice or text to open apps and sites, run your Shortcuts, find a setting, or tidy files in folders you
          approve. {brand.assistantName} always shows its plan first, and it asks before anything that installs, deletes, sends, spends, or
          changes settings.
        </p>
        <FeatureList
          items={[
            { icon: 'app-window', title: 'Apps and sites', body: 'Open what you need without hunting for it.' },
            { icon: 'shell', title: 'Shortcuts', body: 'Run the Shortcuts you already made.' },
            { icon: 'settings', title: 'Settings', body: 'Find the right pane and switch.' },
            { icon: 'folder', title: 'Files', body: 'Tidy files, only in folders you approve.' },
          ]}
        />
        <p className="prose-body text-ink-muted">
          Agent runs on the device with Apple Intelligence, so it needs Apple Intelligence turned on. It works with networking off.
        </p>
      </div>
    </div>
  );
}

/* ------------------------------------------------------------------ Code */

function TerminalMock() {
  return (
    <figure className="m-0" aria-label="Example: Scribe shapes a spoken idea into a task, Code shows a diff and asks before running tests.">
      <PxWindow title="Code: ~/notes" bodyClassName="bg-paper-sunken">
        <div className="label-px grid gap-4 p-4 leading-6 [&_*]:leading-6">
          <p className="whitespace-normal text-ink">
            <span className="text-ink-muted">you said </span>
            “the settings page needs a dark mode switch, no new packages, and it should remember the choice”
          </p>
          <dl className="grid gap-x-4 gap-y-1 sm:grid-cols-[8.5rem_1fr]">
            <dt className="text-ink-muted">Goal</dt>
            <dd className="text-ink">Add a dark mode switch to the settings page.</dd>
            <dt className="text-ink-muted">Context</dt>
            <dd className="text-ink">React app in ~/notes. Theme colors live in src/theme.css.</dd>
            <dt className="text-ink-muted">Constraints</dt>
            <dd className="text-ink">No new packages.</dd>
            <dt className="text-ink-muted">Done when</dt>
            <dd className="text-ink">The choice survives a reload.</dd>
          </dl>
          <div className="grid">
            <p className="text-ink">edit src/settings.tsx</p>
            <pre className="whitespace-pre-wrap break-all">
              <span className="block bg-paper text-ink-muted line-through decoration-1">{'- <Toggle label="Dark mode" disabled />'}</span>
              <span className="block bg-paper-raised text-ink">{'+ <Toggle label="Dark mode" checked={dark}'}</span>
              <span className="block bg-paper-raised text-ink">{'+   onChange={setDark} />'}</span>
            </pre>
          </div>
          <p className="flex flex-wrap items-center gap-x-3 gap-y-2 text-ink">
            <span>run npm test?</span>
            <span aria-hidden="true" className="px-frame px-btn px-btn--secondary px-btn--sm cursor-default">
              Allow once
            </span>
            <span aria-hidden="true" className="px-frame px-btn px-btn--secondary px-btn--sm cursor-default">
              Deny
            </span>
          </p>
        </div>
      </PxWindow>
    </figure>
  );
}

function CodePanel() {
  return (
    <div className="grid items-start gap-8 lg:grid-cols-[514px_1fr] lg:gap-12">
      <div className="grid gap-8">
        <FramedScene id="code" />
      </div>
      <div className="grid gap-6">
        <PanelHeading title="Code" rest="runs on the API key you already have." />
        <p className="prose-body text-ink">
          A coding terminal that works with Anthropic first, plus OpenAI-compatible providers. Keys live in the macOS Keychain. Code reads
          and edits files only in a folder you choose, runs commands only with your permission, and shows every change as a diff.
        </p>
        <p className="prose-body text-ink">
          Talk through an idea and Scribe turns it into a structured task: goal, context, constraints, and done when.
        </p>
        <TerminalMock />
        <p className="prose-body text-ink-muted">Code talks to your provider over the network. It is the one mode that does.</p>
      </div>
    </div>
  );
}

/* ------------------------------------------------------------------ tabs */

const PANELS: Record<ModeId, () => ReactNode> = { scribe: ScribePanel, agent: AgentPanel, code: CodePanel };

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
    <section id="modes" aria-labelledby="modes-title" className="border-t border-ink bg-paper py-20 sm:py-28">
      <div className="mx-auto grid max-w-6xl gap-10 px-4 sm:px-6 md:gap-14">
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
                      'px-frame flex w-full flex-col items-start gap-2 p-3 text-left sm:gap-3 sm:p-4',
                      active ? '[--frame-fill:var(--paper-raised)]' : '[--frame-color:var(--rule)] [--frame-fill:var(--paper)] hover:[--frame-fill:var(--paper-sunken)]',
                      'focus-visible:outline-none',
                    )}
                  >
                    <span className="flex flex-col items-start gap-2 sm:flex-row sm:items-center sm:gap-3">
                      <span className={cn('shrink-0', !active && 'opacity-80')} aria-hidden="true">
                        <VoiceOrb state="idle" shape={mode.shape} grid={16} scale={2} label="" />
                      </span>
                      <span className="h-disp-1 text-ink">{mode.title}</span>
                    </span>
                    <span className="hidden text-[16px] leading-6 text-ink-muted md:block">{mode.summary}</span>
                    <span
                      aria-hidden="true"
                      className={cn('block h-1 w-8', active ? (mode.id === 'scribe' ? 'bg-sepia' : mode.id === 'agent' ? 'bg-moss' : 'bg-slate') : 'bg-transparent')}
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
                <Panel />
              </div>
            );
          })}
        </div>
      </div>
    </section>
  );
}
