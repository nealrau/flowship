/*
 * Extra gallery sections. Each restyled component adds one function component
 * here (rendering a <Section> from ./gallery-kit) and registers it in
 * EXTRA_SECTIONS. Interface components from 21st.dev, restyled to the pixel
 * system, follow the sound section; see docs/design/components-app.md.
 */
import { useEffect, useRef, useState, type ComponentType, type ReactNode } from 'react';
import { SOUNDS, playSound, useSoundPreference, type SoundName } from '@ui/sound/sfx';
import { Button, type ButtonProps } from '@ui/components/button';
import { Keycap, Shortcut } from '@ui/components/keycap';
import { MODE_LABEL, type FlowMode } from '@ui/components/pixel';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { Switch } from '@ui/components/switch';
import { Slider } from '@ui/components/slider';
import { ModeSwitcher, SegmentedControl, modeTabIds } from '@ui/components/segmented-control';
import { Field, Input, Select, Textarea, type SelectOption } from '@ui/components/input';
import { Stepper, type StepItem } from '@ui/components/stepper';
import { DownloadProgress, ProgressBar } from '@ui/components/progress';
import { FrameLayer } from '@ui/components/pixel';
import { Dialog } from '@ui/components/dialog';
import { CommandPalette, CommandPanel, type CommandItem } from '@ui/components/command-palette';
import { ToastStack, useToasts, type ToastItem } from '@ui/components/toast';
import { HistoryList, type HistoryEntry } from '@ui/components/history-list';
import { ActionLog, type ActionLogItem } from '@ui/components/action-log';
import { Terminal } from '@ui/components/terminal';
import { DiffView } from '@ui/components/diff-view';
import { ApprovalCard, ApprovalDetail, ApprovalDialog, type ApprovalDecision } from '@ui/components/approval-card';
import { UpdateButton, type UpdateState } from '@ui/components/update-button';
import { Tooltip } from '@ui/components/tooltip';
import { PixelWindow, PixelWindowStack } from '@ui/components/pixel-window';
import { Section, Specimen } from './gallery-kit';
import { MODELS as NAMES } from '@/lib/model-names';

function SoundSection() {
  const sound = useSoundPreference(true);
  return (
    <Section
      id="sound"
      title="Sound"
      note="Original chiptune blips, synthesized from one recipe file for the app, this gallery, and the site. Quiet, short, stepped volume. Click to hear each one."
    >
      <Specimen label={sound.on ? 'interface sounds on' : 'interface sounds off'}>
        <button type="button" onClick={() => sound.set(!sound.on)} className="px-frame font-pixel text-px-1 px-3 py-1 text-ink" aria-pressed={sound.on}>
          {sound.on ? 'sound: on' : 'sound: off'}
        </button>
      </Specimen>
      {(Object.keys(SOUNDS) as SoundName[]).map((name) => (
        <Specimen key={name} label={SOUNDS[name].when}>
          <button
            type="button"
            onClick={() => playSound(name)}
            className="px-frame font-pixel text-px-1 w-24 px-3 py-2 text-left text-ink hover:[--frame-fill:var(--paper-sunken)] active:translate-y-px"
          >
            {name}
          </button>
        </Specimen>
      ))}
    </Section>
  );
}

/* ------------------------------------------------------------ gallery kit */

/** A specimen that may span the row. */
function Wide({ label, children, className = 'w-full' }: { label: string; children: ReactNode; className?: string }) {
  return (
    <figure className={`flex min-w-0 flex-col items-start gap-2 ${className}`}>
      <div className="w-full min-w-0">{children}</div>
      <figcaption className="font-pixel text-px-1 text-ink-faint">{label}</figcaption>
    </figure>
  );
}

/** Rows of one component against columns of states. */
function StateGrid({ columns, rows }: { columns: string[]; rows: { label: string; cells: ReactNode[] }[] }) {
  return (
    <div className="grid items-center gap-x-6 gap-y-4" style={{ gridTemplateColumns: `max-content repeat(${columns.length}, max-content)` }}>
      <span />
      {columns.map((c) => (
        <span key={c} className="font-pixel text-px-1 text-ink-faint">
          {c}
        </span>
      ))}
      {rows.map((row) => [
        <span key={`${row.label}-label`} className="font-pixel text-px-1 text-ink-muted">
          {row.label}
        </span>,
        ...row.cells.map((cell, i) => (
          <span key={`${row.label}-${i}`} className="flex items-center">
            {cell}
          </span>
        )),
      ])}
    </div>
  );
}

/* ---------------------------------------------------------------- buttons */

const VARIANTS: { variant: NonNullable<ButtonProps['variant']>; label: string; text: string }[] = [
  { variant: 'primary', label: 'primary', text: 'Insert' },
  { variant: 'secondary', label: 'secondary', text: 'Copy' },
  { variant: 'ghost', label: 'ghost', text: 'Cancel' },
  { variant: 'danger', label: 'danger', text: 'Delete' },
];

function ButtonSection() {
  return (
    <Section
      id="button"
      title="Button and keycap"
      note="Built on the shadcn/ui Button pattern. Primary stands on a hard pixel shadow, lifts 1 px on hover while the shadow holds still, and presses 2 px into it, all instant. Danger is a quiet mark highlighter, because red only ever means the microphone is live. Keycaps show shortcuts in Inkstep Mono."
    >
      <Wide label="every role in every state">
        <StateGrid
          columns={['default', 'hover', 'pressed', 'focus', 'disabled', 'loading']}
          rows={VARIANTS.map(({ variant, label, text }) => ({
            label,
            cells: [
              <Button key="d" variant={variant}>{text}</Button>,
              <Button key="h" variant={variant} demoState="hover">{text}</Button>,
              <Button key="a" variant={variant} demoState="active">{text}</Button>,
              <Button key="f" variant={variant} demoState="focus">{text}</Button>,
              <Button key="x" variant={variant} disabled>{text}</Button>,
              <Button key="l" variant={variant} loading>{text}</Button>,
            ],
          }))}
        />
      </Wide>
      <Specimen label="sizes sm, md, lg">
        <span className="flex items-end gap-3">
          <Button size="sm">Small</Button>
          <Button size="md">Medium</Button>
          <Button size="lg" variant="primary">Large</Button>
        </span>
      </Specimen>
      <Specimen label="icon only">
        <span className="flex items-end gap-3">
          <Button size="icon-sm" variant="ghost" aria-label="Copy">
            <PixelIcon name="copy" />
          </Button>
          <Button size="icon" aria-label="Search">
            <PixelIcon name="search" />
          </Button>
          <Button size="icon" variant="primary" aria-label="Insert">
            <PixelIcon name="check" />
          </Button>
          <Button size="icon" variant="danger" aria-label="Delete">
            <PixelIcon name="trash" />
          </Button>
        </span>
      </Specimen>
      <Specimen label="glyph and shortcut">
        <Button icon={<PixelIcon name="search" />} trailing={<Shortcut keys={['cmd', 'k']} size="sm" />}>
          Search
        </Button>
      </Specimen>
      <Specimen label="keycaps">
        <span className="flex flex-wrap items-end gap-2">
          {['fn', 'esc', 'cmd', 'option', 'shift', 'ctrl', 'enter', 'tab', 'space', 'k'].map((k) => (
            <Keycap key={k} k={k} />
          ))}
        </span>
      </Specimen>
      <Specimen label="fn held, small caps">
        <span className="flex items-end gap-2">
          <Keycap k="fn" pressed />
          <Keycap k="cmd" size="sm" />
          <Keycap k="esc" size="sm" />
        </span>
      </Specimen>
      <Specimen label="combinations">
        <span className="flex flex-col items-start gap-2">
          <Shortcut keys={['cmd', 'k']} />
          <Shortcut keys={['option', 'space']} />
          <Shortcut keys={['cmd', 'shift', 'k']} pressed={[true, true, false]} />
        </span>
      </Specimen>
    </Section>
  );
}

/* ----------------------------------------------------------------- switch */

function SwitchSection() {
  const [sounds, setSounds] = useState(true);
  return (
    <Section
      id="switch"
      title="Switch"
      note="Adapted from Switch (halaska-studio). The thumb steps across in four 4 px moves and widens while held; on inverts the track to ink, so state reads from position and fill."
    >
      <Specimen label="off">
        <Switch label="Launch at login" />
      </Specimen>
      <Specimen label="on, live">
        <Switch label="Interface sounds" checked={sounds} onCheckedChange={setSounds} />
      </Specimen>
      <Specimen label="with description">
        <Switch label="Smart formatting" description="Lists, numbers and punctuation, cleaned up as you talk." defaultChecked />
      </Specimen>
      <Specimen label="focus">
        <Switch aria-label="Focus example" demoState="focus" defaultChecked />
      </Specimen>
      <Specimen label="held, off and on">
        <span className="flex gap-3">
          <Switch aria-label="Held off" demoState="pressed" />
          <Switch aria-label="Held on" demoState="pressed" defaultChecked />
        </span>
      </Specimen>
      <Specimen label="disabled, off and on">
        <span className="flex gap-3">
          <Switch aria-label="Disabled off" disabled />
          <Switch aria-label="Disabled on" disabled defaultChecked />
        </span>
      </Specimen>
      <Specimen label="small, off and on">
        <span className="flex gap-3">
          <Switch aria-label="Small off" size="sm" />
          <Switch aria-label="Small on" size="sm" defaultChecked />
        </span>
      </Specimen>
    </Section>
  );
}

/* ----------------------------------------------------------------- slider */

const seconds = (v: number) => `${v.toFixed(1)} s`;

function SliderSection() {
  const [silence, setSilence] = useState(1.5);
  return (
    <Section
      id="slider"
      title="Slider"
      note="Adapted from Slider (originui). Arrows, Page Up and Down, Home and End move it; the value bubble shows while dragging. Positions snap to whole pixels."
    >
      <Wide label={`silence timeout ${seconds(silence)}, live with ticks`} className="w-64">
        <div className="pt-8">
          <Slider aria-label="Silence timeout" min={0.5} max={5} step={0.5} value={silence} onValueChange={setSilence} formatValue={seconds} ticks />
        </div>
      </Wide>
      <Wide label="default" className="w-48">
        <Slider aria-label="Default slider" defaultValue={40} />
      </Wide>
      <Wide label="dragging, bubble showing" className="w-48">
        <div className="pt-8">
          <Slider aria-label="Dragging example" defaultValue={65} demoState="drag" formatValue={(v) => `${v}%`} />
        </div>
      </Wide>
      <Wide label="always shows value" className="w-48">
        <div className="pt-8">
          <Slider aria-label="Mic sensitivity" defaultValue={20} showValue="always" formatValue={(v) => `${v}%`} />
        </div>
      </Wide>
      <Wide label="focus" className="w-48">
        <Slider aria-label="Focus example" defaultValue={50} demoState="focus" />
      </Wide>
      <Wide label="minimum and maximum" className="w-48">
        <div className="flex flex-col gap-2">
          <Slider aria-label="At minimum" defaultValue={0} />
          <Slider aria-label="At maximum" defaultValue={100} />
        </div>
      </Wide>
      <Wide label="disabled" className="w-48">
        <Slider aria-label="Disabled slider" defaultValue={30} disabled />
      </Wide>
    </Section>
  );
}

/* --------------------------------------------------------------- segments */

const MODE_NOTE: Record<FlowMode, string> = {
  scribe: 'Scribe writes down what you say and inserts it where your cursor is.',
  agent: 'Agent plans and acts across your apps, and asks before anything it cannot undo.',
  code: 'Code works in your repository and shows every command and diff before it runs.',
};

function ModeSwitcherDemo() {
  const [mode, setMode] = useState<FlowMode>('scribe');
  const ids = modeTabIds('gallery-mode', mode);
  return (
    <div className="flex flex-col items-start gap-3">
      <ModeSwitcher idPrefix="gallery-mode" value={mode} onValueChange={setMode} />
      <p id={ids.panel} role="tabpanel" aria-labelledby={ids.tab} className="max-w-sm text-[14px] leading-5 text-ink-muted">
        {MODE_NOTE[mode]}
      </p>
    </div>
  );
}

function SegmentedSection() {
  return (
    <Section
      id="segmented"
      title="Segmented control"
      note="Adapted from Segmented Control (halaska-studio). The mode switcher is a tablist; each tab carries its orb's shape in its pigment. The selected segment is pressed into the track: a sunken well with a dark top and left edge and a light bottom and right edge, its label nudged 1 px down and right. Flat segments lift 1 px on hover and press in at once."
    >
      <Wide label="before: raised tile" className="w-fit">
        <ModeSwitcher appearance="raised" defaultValue="agent" aria-label="Mode, before" />
      </Wide>
      <Wide label="after: indented" className="w-fit">
        <ModeSwitcher defaultValue="agent" aria-label="Mode, after" />
      </Wide>
      <Wide label="small, as in the sidebar: before and after" className="w-fit">
        <span className="flex flex-col items-start gap-3">
          <ModeSwitcher size="sm" appearance="raised" defaultValue="scribe" aria-label="Mode, small, before" />
          <ModeSwitcher size="sm" defaultValue="scribe" aria-label="Mode, small, after" />
        </span>
      </Wide>
      <Wide label="hovering Code: it lifts 1 px" className="w-fit">
        <ModeSwitcher defaultValue="agent" demo={{ hover: 'code' }} aria-label="Mode, hovering Code" />
      </Wide>
      <Wide label="pressing Code: it indents at once" className="w-fit">
        <ModeSwitcher defaultValue="agent" demo={{ press: 'code' }} aria-label="Mode, pressing Code" />
      </Wide>
      <Wide label="keyboard focus on the selected segment" className="w-fit">
        <ModeSwitcher defaultValue="agent" demo={{ focus: 'agent' }} aria-label="Mode, focused" />
      </Wide>
      <Wide label="mode switcher, live, with its panel" className="w-96">
        <ModeSwitcherDemo />
      </Wide>
      {(['scribe', 'agent', 'code'] as const).map((mode) => (
        <Wide key={mode} label={`${MODE_LABEL[mode]} selected`} className="w-fit">
          <ModeSwitcher value={mode} aria-label={`Mode, ${MODE_LABEL[mode]} selected`} />
        </Wide>
      ))}
      <Wide label="code unavailable" className="w-fit">
        <ModeSwitcher defaultValue="scribe" disabledModes={['code']} aria-label="Mode, code unavailable" />
      </Wide>
      <Specimen label="radio, after dictation">
        <SegmentedControl
          kind="radio"
          aria-label="After dictation"
          defaultValue="insert"
          options={[
            { value: 'insert', label: 'Insert' },
            { value: 'copy', label: 'Copy' },
            { value: 'both', label: 'Both' },
          ]}
        />
      </Specimen>
      <Specimen label="small">
        <SegmentedControl
          kind="radio"
          size="sm"
          aria-label="Theme"
          defaultValue="system"
          options={[
            { value: 'system', label: 'system' },
            { value: 'light', label: 'light' },
            { value: 'dark', label: 'dark' },
          ]}
        />
      </Specimen>
      <Wide label="disabled" className="w-fit">
        <ModeSwitcher defaultValue="agent" disabled aria-label="Mode, disabled" />
      </Wide>
    </Section>
  );
}

/* ------------------------------------------------------------------ input */

const MODELS: SelectOption[] = [
  { value: 'sounder', label: NAMES.sounder.name, hint: '477 MB' },
  { value: 'europe', label: NAMES.sounderEurope.name, hint: '487 MB' },
  { value: 'world', label: NAMES.sounderWorld.name, hint: '537 MB' },
  { value: 'helm', label: NAMES.helm.name, hint: '2.5 GB', disabled: true },
  { value: 'tiller', label: NAMES.tiller.name, hint: '1.1 GB' },
];

function AutoGrowDemo() {
  const [text, setText] = useState('Hey Ashlee, can we move the sync to 4 and bring the Q4 numbers?');
  return (
    <Field label="Correction" hint="Grows with the text, up to six lines.">
      <Textarea value={text} onChange={(e) => setText(e.target.value)} autoGrow maxRows={6} rows={2} />
    </Field>
  );
}

function InputSection() {
  return (
    <Section
      id="input"
      title="Input, textarea, select"
      note="The pixel border idea is from 8-bit Input (8bitcn by theorcdev). Wells sit on paper-sunken behind a stepped frame. Errors underline in mark and say what to do; red never appears."
    >
      <Wide label="empty, placeholder" className="w-64">
        <Field label="Name">
          <Input placeholder="What should FlowShip call you?" />
        </Field>
      </Wide>
      <Wide label="filled, with hint" className="w-64">
        <Field label="Custom word" hint="Spelled exactly as you want it typed.">
          <Input defaultValue="Ashlee" />
        </Field>
      </Wide>
      <Wide label="focus" className="w-64">
        <Field label="Snippet trigger">
          <Input defaultValue="sig" demoState="focus" />
        </Field>
      </Wide>
      <Wide label="invalid" className="w-64">
        <Field label="API key" error="That key is too short. Paste the whole key.">
          <Input defaultValue="sk-12" />
        </Field>
      </Wide>
      <Wide label="disabled" className="w-64">
        <Field label="Workspace" disabled>
          <Input defaultValue="Personal" />
        </Field>
      </Wide>
      <Wide label="read only" className="w-64">
        <Field label="Model folder">
          <Input readOnly defaultValue="~/Library/Application Support/FlowShip/models" />
        </Field>
      </Wide>
      <Wide label="search with glyph and keycap" className="w-64">
        <Input aria-label="Search history" type="search" placeholder="Search history" leading={<PixelIcon name="search" />} trailing={<Keycap k="/" size="sm" />} />
      </Wide>
      <Wide label="textarea, live auto-grow" className="w-72">
        <AutoGrowDemo />
      </Wide>
      <Wide label="textarea, invalid" className="w-64">
        <Field label="Instructions" error="Keep it under 500 characters.">
          <Textarea rows={3} defaultValue="Always answer in French, and sign every email with my full name and title and phone number and..." />
        </Field>
      </Wide>
      <Wide label="select, empty" className="w-64">
        <Field label="Speech model">
          <Select options={MODELS} placeholder="Choose a model" />
        </Field>
      </Wide>
      <Wide label="select, chosen" className="w-64">
        <Field label="Speech model" hint="Runs on this Mac. Nothing leaves it.">
          <Select options={MODELS} defaultValue="turbo" />
        </Field>
      </Wide>
      <Wide label="select, open (one option unavailable)" className="w-72 pb-48">
        <Field label="Speech model">
          <Select options={MODELS} defaultValue="base" open />
        </Field>
      </Wide>
      <Wide label="select, focus" className="w-64">
        <Field label="Language">
          <Select options={[{ value: 'en', label: 'English' }, { value: 'fr', label: 'French' }]} defaultValue="en" demoState="focus" />
        </Field>
      </Wide>
      <Wide label="select, invalid" className="w-64">
        <Field label="Microphone" error="That microphone is unplugged. Pick another.">
          <Select options={[{ value: 'usb', label: 'USB Audio Device' }, { value: 'built-in', label: 'MacBook Pro Microphone' }]} defaultValue="usb" />
        </Field>
      </Wide>
      <Wide label="select, disabled" className="w-64">
        <Field label="Output device" disabled>
          <Select options={[{ value: 'system', label: 'System default' }]} defaultValue="system" />
        </Field>
      </Wide>
    </Section>
  );
}

/* ---------------------------------------------------------------- stepper */

const ONBOARDING: StepItem[] = [
  { title: 'Microphone', description: 'Allow FlowShip to hear you.' },
  { title: 'Accessibility', description: 'So it can type where your cursor is.' },
  { title: 'Hold fn', description: 'Practice once.' },
  { title: 'Model', description: 'Download a speech model.' },
  { title: 'Done' },
];

function LiveStepper() {
  const [step, setStep] = useState(1);
  return (
    <div className="flex flex-col gap-4">
      <Stepper items={ONBOARDING} current={step} clickable onStepChange={setStep} aria-label="Onboarding" />
      <span className="flex gap-2">
        <Button size="sm" onClick={() => setStep((s) => Math.max(0, s - 1))} disabled={step === 0}>
          Back
        </Button>
        <Button size="sm" variant="primary" onClick={() => setStep((s) => Math.min(ONBOARDING.length, s + 1))} disabled={step === ONBOARDING.length}>
          {step >= ONBOARDING.length - 1 ? 'Finish' : 'Next'}
        </Button>
      </span>
    </div>
  );
}

function StepperSection() {
  return (
    <Section
      id="stepper"
      title="Stepper"
      note="Adapted from Steps (adit-firdaus). Complete, current, upcoming and error read from the marker's shape, not its color, and finished steps can be pressed to go back. The dotted connector fills in six steps."
    >
      <Wide label="onboarding, live: finished steps go back">
        <LiveStepper />
      </Wide>
      <Wide label="vertical, with descriptions" className="w-72">
        <Stepper items={ONBOARDING} current={3} orientation="vertical" aria-label="Onboarding, vertical" />
      </Wide>
      <Wide label="a step that needs attention" className="w-[480px]">
        <Stepper
          items={[
            { title: 'Microphone' },
            { title: 'Accessibility', status: 'error', description: 'Turn FlowShip on in System Settings.' },
            { title: 'Hold fn' },
            { title: 'Model' },
          ]}
          current={1}
          aria-label="Onboarding with an error"
        />
      </Wide>
      <Wide label="all done" className="w-[480px]">
        <Stepper items={ONBOARDING.slice(0, 4)} current={4} aria-label="Onboarding complete" />
      </Wide>
    </Section>
  );
}

/* --------------------------------------------------------------- progress */

const TOTAL = 1_620_000_000;

function LiveDownload() {
  const [received, setReceived] = useState(412_000_000);
  const [paused, setPaused] = useState(false);
  const done = received >= TOTAL;
  useEffect(() => {
    if (paused || done) return;
    const id = window.setInterval(() => setReceived((r) => Math.min(TOTAL, r + 24_000_000)), 250);
    return () => window.clearInterval(id);
  }, [paused, done]);
  return (
    <DownloadProgress
      name={NAMES.sounderWorld.name}
      detail={`Runs on ${NAMES.sounderWorld.runsOn}. About 100 languages`}
      state={done ? 'complete' : paused ? 'paused' : 'downloading'}
      received={received}
      total={TOTAL}
      bytesPerSecond={paused ? undefined : 96_000_000}
      actions={
        done ? (
          <Button size="sm" variant="ghost" onClick={() => setReceived(0)}>
            Again
          </Button>
        ) : (
          <Button size="sm" variant="ghost" icon={<PixelIcon name={paused ? 'play' : 'pause'} />} onClick={() => setPaused((p) => !p)}>
            {paused ? 'Resume' : 'Pause'}
          </Button>
        )
      }
    />
  );
}

function ProgressSection() {
  return (
    <Section
      id="progress"
      title="Progress"
      note="The stepped fill is from 8-bit XP Bar (8bitcn by theorcdev). The bar fills in whole 4 px blocks and only reads full when the download is done. Checking runs a three-block runner, one block per step."
    >
      <Wide label="download, live" className="w-96">
        <LiveDownload />
      </Wide>
      <Wide label="queued" className="w-96">
        <DownloadProgress name={NAMES.sounder.name} state="queued" received={0} total={477_000_000} actions={<Button size="sm" variant="ghost">Cancel</Button>} />
      </Wide>
      <Wide label="paused" className="w-96">
        <DownloadProgress name={NAMES.hailer.name} state="paused" received={28_000_000} total={66_000_000} actions={<Button size="sm" variant="ghost" icon={<PixelIcon name="play" />}>Resume</Button>} />
      </Wide>
      <Wide label="checking" className="w-96">
        <DownloadProgress name={NAMES.sounderWorld.name} state="verifying" received={TOTAL} total={TOTAL} />
      </Wide>
      <Wide label="complete" className="w-96">
        <DownloadProgress name={NAMES.tiller.name} detail={`Runs on ${NAMES.tiller.runsOn}`} state="complete" received={1_107_000_000} total={1_107_000_000} />
      </Wide>
      <Wide label="failed" className="w-96">
        <DownloadProgress
          name={NAMES.helm.name}
          state="failed"
          received={1_210_000_000}
          total={2_497_000_000}
          error="The connection dropped. FlowShip keeps what it has and resumes from there."
          actions={<Button size="sm">Try again</Button>}
        />
      </Wide>
      <Wide label="bare bars: 0, 26, 100 percent, and unknown" className="w-64">
        <div className="flex flex-col gap-3">
          <ProgressBar value={0} aria-label="Empty" />
          <ProgressBar value={26} aria-label="26 percent" />
          <ProgressBar value={100} aria-label="Full" />
          <ProgressBar value={null} aria-label="Working" />
        </div>
      </Wide>
    </Section>
  );
}

/* ------------------------------------------------------- shared demo data */

/** A fixed "now" so groups and relative times stay stable: Wednesday, December 2, 2026, 3:30 PM. */
const NOW = new Date(2026, 11, 2, 15, 30).getTime();
const minutesAgo = (m: number) => NOW - m * 60_000;
const dayAt = (daysAgo: number, h: number, m: number) => new Date(2026, 11, 2 - daysAgo, h, m).getTime();

/** A framed surface for panels shown in place. */
function PanelFrame({ children }: { children: ReactNode }) {
  return (
    <div className="relative isolate w-full">
      <FrameLayer lg shadow />
      {children}
    </div>
  );
}

/* ---------------------------------------------------------------- palette */

const COMMANDS: CommandItem[] = [
  { group: 'Dictation', label: 'Start dictation', shortcut: ['fn'] },
  { group: 'Dictation', label: 'Start hands-free dictation', shortcut: ['fn', 'space'] },
  { group: 'Dictation', label: 'Paste last transcript', shortcut: ['cmd', 'shift', 'v'] },
  { group: 'Modes', label: 'Switch to Scribe', shortcut: ['cmd', '1'] },
  { group: 'Modes', label: 'Switch to Agent', shortcut: ['cmd', '2'] },
  { group: 'Modes', label: 'Switch to Code', shortcut: ['cmd', '3'] },
  { group: 'Go to', label: 'History', shortcut: ['cmd', 'y'] },
  { group: 'Go to', label: 'Settings', shortcut: ['cmd', ','] },
  { group: 'Go to', label: 'Models', keywords: 'download sounder speech' },
  { group: 'Help', label: 'Practice the fn key' },
  { group: 'Help', label: 'Report a problem' },
];

function PaletteSection() {
  const [ran, setRan] = useState<string | null>(null);
  return (
    <Section
      id="command-palette"
      title="Command palette"
      note="Adapted from px-command (lumesec). Press Command K anywhere on this page. Arrows move, Enter runs, Escape closes. The highlight is an inverted ink row that jumps; there is no spring."
    >
      <Wide label={ran ? `live, last ran: ${ran}` : 'live trigger, or press Command K'} className="w-80">
        <CommandPalette items={COMMANDS} hotkey onCommand={(item) => setRan(item.label)} />
      </Wide>
      <Wide label="open, grouped" className="w-[440px]">
        <PanelFrame>
          <CommandPanel items={COMMANDS} onRun={() => {}} />
        </PanelFrame>
      </Wide>
      <Wide label="searching sw: matched letters underlined" className="w-[440px]">
        <PanelFrame>
          <CommandPanel items={COMMANDS} onRun={() => {}} defaultQuery="sw" />
        </PanelFrame>
      </Wide>
      <Wide label="no matches" className="w-[440px]">
        <PanelFrame>
          <CommandPanel items={COMMANDS} onRun={() => {}} defaultQuery="zebra" />
        </PanelFrame>
      </Wide>
    </Section>
  );
}

/* ----------------------------------------------------------------- toasts */

const SAMPLE_TOASTS: ToastItem[] = [
  { id: 'a', kind: 'success', title: 'Inserted in Notes', message: '42 words, cleaned up.', createdAt: minutesAgo(0) },
  { id: 'b', kind: 'info', title: 'Model ready', message: `${NAMES.sounderWorld.name} is on this Mac.`, createdAt: minutesAgo(4) },
  { id: 'c', kind: 'warning', title: 'Microphone busy', message: 'Zoom is using it. FlowShip will wait.', createdAt: minutesAgo(12) },
];

const TOAST_POOL: Omit<ToastItem, 'id' | 'createdAt'>[] = [
  { kind: 'success', title: 'Copied to the clipboard', message: 'Paste it anywhere with Command V.' },
  { kind: 'info', title: 'Agent finished', message: 'Three events moved to next week.' },
  { kind: 'warning', title: 'Accessibility is off', message: 'FlowShip cannot type until you turn it on.' },
];

function LiveToasts() {
  const toasts = useToasts({ max: 6, duration: 9000 });
  const [count, setCount] = useState(0);
  const add = (kind: 'info' | 'success' | 'warning') => {
    const base = TOAST_POOL.find((t) => t.kind === kind) ?? TOAST_POOL[0];
    if (!base) return;
    toasts.push(kind === 'success' && count % 2 === 1 ? { ...base, action: { label: 'Undo', onAction: () => toasts.clear() } } : base);
    setCount((c) => c + 1);
  };
  return (
    <div className="flex flex-col gap-3">
      <ToastStack items={toasts.items} onDismiss={toasts.dismiss} onClearAll={toasts.clear} onHoldChange={toasts.hold} />
      <span className="flex flex-wrap gap-2">
        <Button size="sm" icon={<PixelIcon name="info" />} onClick={() => add('info')}>
          Info
        </Button>
        <Button size="sm" icon={<PixelIcon name="check" />} onClick={() => add('success')}>
          Success
        </Button>
        <Button size="sm" icon={<PixelIcon name="warning" />} onClick={() => add('warning')}>
          Warning
        </Button>
      </span>
    </div>
  );
}

function ToastSection() {
  return (
    <Section
      id="toast"
      title="Toasts"
      note="Adapted from Notification Stack (emiralbayrak038). New cards rise 8 px in four steps, then nothing moves. Hover or tab in to spread the stack; swipe a card sideways or press Escape on it to dismiss it. Timers pause while you look. Warnings sit on mark; red never appears."
    >
      <Wide label="live: add a few, hover, swipe" className="w-96">
        <LiveToasts />
      </Wide>
      <Wide label="collapsed" className="w-96">
        <ToastStack items={SAMPLE_TOASTS} onDismiss={() => {}} now={NOW} />
      </Wide>
      <Wide label="expanded" className="w-96">
        <ToastStack items={SAMPLE_TOASTS} onDismiss={() => {}} now={NOW} defaultExpanded />
      </Wide>
      <Wide label="one card with an action" className="w-96">
        <ToastStack
          header={false}
          items={[{ id: 'u', kind: 'info', title: 'Deleted 3 entries', message: 'From your history.', createdAt: NOW, action: { label: 'Undo', onAction: () => {} } }]}
          onDismiss={() => {}}
          now={NOW}
        />
      </Wide>
      <Wide label="empty" className="w-96">
        <ToastStack items={[]} onDismiss={() => {}} onClearAll={() => {}} />
      </Wide>
    </Section>
  );
}

/* ---------------------------------------------------------------- history */

const HISTORY: HistoryEntry[] = [
  { id: 'h1', mode: 'scribe', title: 'Hey Ashlee, can we move the sync to 4', preview: 'Hey Ashlee, can we move the sync to 4 and bring the Q4 numbers?', updatedAt: dayAt(0, 15, 12), status: 'unread' },
  { id: 'h2', mode: 'agent', title: 'Book a table for Friday at 7', updatedAt: dayAt(0, 14, 40), status: 'needs-input' },
  { id: 'h3', mode: 'code', title: 'Fix the flaky router test', updatedAt: dayAt(0, 13, 5), status: 'running' },
  { id: 'h4', mode: 'scribe', title: 'Notes for the design review', preview: 'Hero scene, pixel type, the orb in three modes', updatedAt: dayAt(0, 10, 22), pinned: true },
  { id: 'h5', mode: 'agent', title: 'Move invoices to the Taxes folder', updatedAt: dayAt(1, 17, 48), status: 'failed' },
  { id: 'h6', mode: 'scribe', title: 'Reply to the landlord about the sink', updatedAt: dayAt(1, 9, 3) },
  { id: 'h7', mode: 'code', title: 'Add a dark theme toggle', updatedAt: dayAt(2, 16, 30) },
  { id: 'h8', mode: 'scribe', title: 'Grocery list', preview: 'oat milk, eggs, coffee beans, lemons', updatedAt: dayAt(5, 8, 15) },
  { id: 'h9', mode: 'scribe', title: 'Thank-you note to Priya', updatedAt: dayAt(40, 12, 0) },
];

function LiveHistory() {
  const [entries, setEntries] = useState(HISTORY);
  const [active, setActive] = useState('h2');
  const [note, setNote] = useState('');
  return (
    <div className="flex flex-col gap-2">
      <HistoryList
        entries={entries}
        activeId={active}
        now={NOW}
        onSelect={(entry) => setActive(entry.id)}
        onRename={(entry, title) => setEntries((list) => list.map((e) => (e.id === entry.id ? { ...e, title } : e)))}
        onDelete={(entry) => setEntries((list) => list.filter((e) => e.id !== entry.id))}
        onCopy={(entry) => setNote(`Copied "${entry.title}"`)}
      />
      <span aria-live="polite" className="min-h-5 text-[13px] leading-5 text-ink-muted">
        {note}
      </span>
    </div>
  );
}

function HistorySection() {
  return (
    <Section
      id="history"
      title="History"
      note="Adapted from Thread List (chatcn by aadixc0de). One row is in the tab order; arrows, Home and End move; F2 renames, Delete deletes, slash jumps to search. Each row carries its mode's mark."
    >
      <Wide label="live: search, select, rename, delete" className="w-[400px]">
        <LiveHistory />
      </Wide>
      <Wide label="searching" className="w-[400px]">
        <HistoryList entries={HISTORY} now={NOW} defaultQuery="sync" activeId="h1" />
      </Wide>
      <Wide label="no matches" className="w-80">
        <HistoryList entries={HISTORY} now={NOW} defaultQuery="zebra" />
      </Wide>
      <Wide label="loading" className="w-80">
        <HistoryList entries={[]} loading searchable={false} />
      </Wide>
      <Wide label="empty" className="w-80">
        <HistoryList entries={[]} searchable={false} />
      </Wide>
    </Section>
  );
}

/* ------------------------------------------------------------- action log */

const ACTIONS: ActionLogItem[] = [
  { id: 'a6', title: 'Searching for a table for four on Friday', app: 'Safari', timestamp: 'now', status: 'running' },
  { id: 'a3', title: 'Send the reply to Ashlee', detail: 'Waiting for you to approve.', app: 'Mail', timestamp: '3:11 PM', status: 'waiting' },
  { id: 'a1', title: 'Moved "Sync with Ashlee" to 4:00 PM', detail: 'Ashlee was sent the new time.', app: 'Calendar', timestamp: '3:12 PM', status: 'done', undoable: true },
  { id: 'a2', title: 'Drafted a reply to Ashlee', detail: 'Saved in Drafts, not sent.', app: 'Mail', timestamp: '3:11 PM', status: 'done', undoable: true },
  { id: 'a4', title: 'Moved 14 invoices to Taxes 2026', app: 'Finder', timestamp: '2:40 PM', status: 'undone', undoable: true },
  { id: 'a5', title: 'Open the shared budget sheet', detail: 'The file is locked by another person.', app: 'Numbers', timestamp: '2:38 PM', status: 'failed' },
];

function LiveActionLog() {
  const [items, setItems] = useState(ACTIONS);
  const [pending, setPending] = useState<string[]>([]);
  const flip = (item: ActionLogItem, status: ActionLogItem['status']) => {
    setPending((p) => [...p, item.id]);
    window.setTimeout(() => {
      setItems((list) => list.map((x) => (x.id === item.id ? { ...x, status } : x)));
      setPending((p) => p.filter((id) => id !== item.id));
    }, 700);
  };
  return <ActionLog items={items} pending={pending} title="Agent actions" onUndo={(i) => flip(i, 'undone')} onRedo={(i) => flip(i, 'done')} onUndoLast={(i) => flip(i, 'undone')} />;
}

function ActionLogSection() {
  return (
    <Section
      id="action-log"
      title="Action log"
      note="Adapted from Audit Log (corr). Every Agent action with its app, time and status; reversible ones carry Undo. Status reads from a glyph and a word: done, running, waiting for you, failed on mark, undone struck through."
    >
      <Wide label="live: undo, redo, filter" className="w-[520px]">
        <LiveActionLog />
      </Wide>
      <Wide label="without filters" className="w-96">
        <ActionLog items={ACTIONS.slice(2, 5)} filters={false} onUndo={() => {}} onRedo={() => {}} />
      </Wide>
      <Wide label="empty" className="w-96">
        <ActionLog items={[]} filters={false} />
      </Wide>
    </Section>
  );
}

/* --------------------------------------------------------------- terminal */

const E = '\u001b';
const RUN_FAIL = [
  ` ${E}[1m${E}[46m RUN ${E}[49m${E}[22m v5.1.2 ${E}[90m~/flowship/apps/desktop${E}[39m\n\n`,
  ` ${E}[42m PASS ${E}[49m src/bridge/mock.test.ts ${E}[90m(4 tests) 12ms${E}[39m\n`,
  ` ${E}[42m PASS ${E}[49m src/lib/router.test.ts ${E}[90m(6 tests) 9ms${E}[39m\n`,
  ` ${E}[41m FAIL ${E}[49m src/lib/task-shaper.test.ts ${E}[90m> shapes a reminder${E}[39m\n`,
  `   ${E}[31mAssertionError: expected 'remind me 4pm' to equal 'Remind me at 4 PM'${E}[39m\n\n`,
  `   ${E}[32m- Expected${E}[39m\n   ${E}[31m+ Received${E}[39m\n\n`,
  `   ${E}[32m- Remind me at 4 PM${E}[39m\n   ${E}[31m+ remind me 4pm${E}[39m\n\n`,
  ` ${E}[1mTest Files${E}[22m  ${E}[31m1 failed${E}[39m | ${E}[32m2 passed${E}[39m (3)\n`,
  ` ${E}[1m     Tests${E}[22m  ${E}[31m1 failed${E}[39m | ${E}[32m10 passed${E}[39m (11)\n`,
  ` ${E}[2m  Duration${E}[22m  1.42s\n`,
];
const RUN_PASS = [
  ` ${E}[1m${E}[46m RUN ${E}[49m${E}[22m v5.1.2 ${E}[90m~/flowship/apps/desktop${E}[39m\n\n`,
  ` ${E}[33mcompiling 3 files${E}[39m 10%\r ${E}[33mcompiling 3 files${E}[39m 60%\r ${E}[33mcompiling 3 files${E}[39m 100%\n`,
  ` ${E}[42m PASS ${E}[49m src/bridge/mock.test.ts ${E}[90m(4 tests) 11ms${E}[39m\n`,
  ` ${E}[42m PASS ${E}[49m src/lib/router.test.ts ${E}[90m(6 tests) 8ms${E}[39m\n`,
  ` ${E}[42m PASS ${E}[49m src/lib/task-shaper.test.ts ${E}[90m(1 test) 3ms${E}[39m\n\n`,
  ` ${E}[1mTest Files${E}[22m  ${E}[32m3 passed${E}[39m (3)\n`,
  ` ${E}[1m     Tests${E}[22m  ${E}[32m11 passed${E}[39m (11)\n`,
  ` ${E}[2m  Duration${E}[22m  1.12s ${E}[34mhttps://vitest.dev${E}[39m\n`,
];

function LiveTerminal() {
  const [chunks, setChunks] = useState(0);
  const [script, setScript] = useState<'fail' | 'pass'>('fail');
  const lines = script === 'fail' ? RUN_FAIL : RUN_PASS;
  const running = chunks < lines.length;
  useEffect(() => {
    if (!running) return;
    const id = window.setTimeout(() => setChunks((c) => c + 1), 320);
    return () => window.clearTimeout(id);
  }, [running, chunks]);
  return (
    <Terminal
      text={lines.slice(0, chunks).join('')}
      command="pnpm test"
      cwd="~/flowship/apps/desktop"
      running={running}
      exitCode={running ? null : script === 'fail' ? 1 : 0}
      height={260}
      actions={
        <Button
          size="sm"
          variant="ghost"
          disabled={running}
          onClick={() => {
            setScript((s) => (s === 'fail' ? 'pass' : 'fail'));
            setChunks(0);
          }}
        >
          Run again
        </Button>
      }
    />
  );
}

function InteractiveTerminal() {
  const [text, setText] = useState(`${E}[90mType a command and press Enter. Ctrl L clears.${E}[39m\n`);
  return (
    <Terminal
      title="zsh"
      cwd="~/flowship"
      text={text}
      maxHeight={160}
      onClear={() => setText('')}
      onCommand={(cmd) => setText((t) => `${t}${E}[90m$${E}[39m ${cmd}\n${cmd ? `${E}[33m${cmd.split(' ')[0]}${E}[39m: not available in the gallery\n` : ''}`)}
      placeholder="ls"
    />
  );
}

function TerminalSection() {
  return (
    <Section
      id="terminal"
      title="Terminal"
      note="Adapted from Terminal (chatcn by aadixc0de). Real ANSI output mapped to tokens: red becomes a mark highlight, green moss, yellow sepia, blue and cyan slate. Wrap, follow, clear and copy live in the header; scrolling up stops following."
    >
      <Wide label="live: a failing run, then Run again passes" className="w-[620px]">
        <LiveTerminal />
      </Wide>
      <Wide label="finished, wrapped" className="w-[420px]">
        <Terminal
          command="git log --oneline -3"
          text={`${E}[33m3f2a91c${E}[39m Add the stepped segmented control and the Scribe, Agent and Code switcher with its pigment ticks\n${E}[33m9b07d44${E}[39m Restyle the slider\n${E}[33m1c5e0aa${E}[39m First pass at the gallery\n`}
          exitCode={0}
          durationMs={84}
          defaultWrap
          maxHeight={160}
        />
      </Wide>
      <Wide label="interactive input line" className="w-[420px]">
        <InteractiveTerminal />
      </Wide>
      <Wide label="waiting for output" className="w-[420px]">
        <Terminal command="pnpm install" text="" running maxHeight={120} />
      </Wide>
    </Section>
  );
}

/* ------------------------------------------------- dialog, approval, diff */

const DIFF = [
  'diff --git a/src/lib/task-shaper.ts b/src/lib/task-shaper.ts',
  '--- a/src/lib/task-shaper.ts',
  '+++ b/src/lib/task-shaper.ts',
  '@@ -12,7 +12,9 @@ export function shapeReminder(text: string) {',
  '   const time = parseTime(text);',
  '-  return `remind me ${time.raw}`;',
  '+  const label = formatTime(time);',
  '+  // Sentence case, and "at" before a time.',
  '+  return `Remind me at ${label}`;',
  ' }',
  ' ',
  ' export function shapeTask(text: string) {',
].join('\n');

const DECISION_WORD: Record<ApprovalDecision, string> = { 'allow-once': 'Allow once', 'always-allow': 'Always allow', deny: 'Deny' };

function LiveApproval() {
  const [open, setOpen] = useState(false);
  const [decision, setDecision] = useState<ApprovalDecision | null>(null);
  const ask = useRef<HTMLButtonElement | null>(null);
  return (
    <div className="flex flex-col items-start gap-2">
      <Button
        ref={ask}
        variant="primary"
        onClick={() => {
          setDecision(null);
          setOpen(true);
        }}
      >
        Ask for approval
      </Button>
      <span aria-live="polite" className="text-[13px] leading-5 text-ink-muted">
        {decision ? `You chose ${DECISION_WORD[decision]}.` : 'Opens the Code prompt as a modal. Focus starts on Deny; Escape denies.'}
      </span>
      <ApprovalDialog
        open={open}
        origin={ask}
        mode="code"
        title="Edit task-shaper.ts"
        description="Code wants to change one function so reminders read in sentence case."
        detail={<DiffView diff={DIFF} maxHeight={200} />}
        alwaysLabel="Always allow edits in src"
        onDecide={(d) => {
          setDecision(d);
          setOpen(false);
        }}
      />
    </div>
  );
}

function PlainDialogDemo() {
  const [open, setOpen] = useState<'button' | 'system' | null>(null);
  const opener = useRef<HTMLButtonElement | null>(null);
  return (
    <>
      <span className="flex flex-wrap gap-2">
        <Button ref={opener} onClick={() => setOpen('button')}>
          Open from here
        </Button>
        <Button variant="ghost" onClick={() => window.setTimeout(() => setOpen('system'), 300)}>
          Open as the system
        </Button>
      </span>
      <Dialog open={open !== null} onOpenChange={(next) => setOpen(next ? open : null)} origin={open === 'button' ? opener : null} aria-labelledby="gallery-dialog-title">
        <div className="flex flex-col gap-3 p-4">
          <h3 id="gallery-dialog-title" className="font-display text-disp-1 text-ink">
            Clear all history?
          </h3>
          <p className="text-[14px] leading-5 text-ink-muted">Everything you dictated on this Mac goes away. Tab stays inside this window; Escape closes it.</p>
          <span className="flex justify-end gap-2">
            <Button variant="ghost" onClick={() => setOpen(null)}>
              Keep it
            </Button>
            <Button variant="danger" onClick={() => setOpen(null)}>
              Clear history
            </Button>
          </span>
        </div>
      </Dialog>
    </>
  );
}

function ApprovalSection() {
  return (
    <Section
      id="approval"
      title="Dialog, approval, diff"
      note="New for FlowShip. Agent and Code ask before acting: Allow once, Always allow, or Deny. The diff never relies on color: every line has a + or - marker, a spoken label, a raised or sunken row and a pigment bar."
    >
      <Wide label="live: the Code prompt as a modal" className="w-80">
        <LiveApproval />
      </Wide>
      <Wide label="live: from a button, outlines grow from it; as the system, it drops in" className="w-80">
        <PlainDialogDemo />
      </Wide>
      <Wide label="Agent prompt with a risk" className="w-[480px]">
        <PanelFrame>
          <ApprovalCard
            mode="agent"
            title="Send the reply to Ashlee"
            description="The draft from 3:11 PM, to Ashlee Park."
            detail={<ApprovalDetail label="Message">{'Subject: Sync at 4\nHey Ashlee, can we move the sync to 4\nand bring the Q4 numbers?'}</ApprovalDetail>}
            risk="Sending cannot be undone."
            alwaysLabel="Always allow emails to Ashlee"
          />
        </PanelFrame>
      </Wide>
      <Wide label="Code prompt for a command" className="w-[480px]">
        <PanelFrame>
          <ApprovalCard
            mode="code"
            title="Run a command in flowship"
            detail={<ApprovalDetail label="Command">rm -rf node_modules && pnpm install</ApprovalDetail>}
            risk="Deletes node_modules (412 MB). The install brings it back."
            alwaysLabel="Always allow pnpm here"
          />
        </PanelFrame>
      </Wide>
      <Wide label="answered: allowed once, always allowed, denied" className="w-[480px]">
        <div className="flex flex-col gap-2">
          <ApprovalCard mode="code" title="Edit task-shaper.ts" decision="allow-once" />
          <ApprovalCard mode="agent" title="Add events to Calendar" decision="always-allow" />
          <ApprovalCard mode="agent" title="Send the reply to Ashlee" decision="deny" />
        </div>
      </Wide>
      <Wide label="diff" className="w-[520px]">
        <DiffView diff={DIFF} />
      </Wide>
      <Wide label="diff, wrapped, no header" className="w-80">
        <DiffView diff={DIFF} wrap bare />
      </Wide>
    </Section>
  );
}

/* ----------------------------------------------------------------- update */

function LiveUpdate() {
  const [state, setState] = useState<UpdateState>('ready');
  const [progress, setProgress] = useState(0);
  useEffect(() => {
    if (state === 'installing') {
      const id = window.setTimeout(() => {
        setProgress(0);
        setState('downloading');
      }, 1500);
      return () => window.clearTimeout(id);
    }
    if (state === 'downloading') {
      if (progress >= 1) {
        setState('ready');
        return;
      }
      const id = window.setTimeout(() => setProgress((p) => Math.min(1, p + 0.2)), 400);
      return () => window.clearTimeout(id);
    }
  }, [state, progress]);
  return <UpdateButton state={state} version="0.4.0" progress={progress} onClick={() => setState('installing')} />;
}

function UpdateSection() {
  return (
    <Section
      id="update"
      title="Update button"
      note="New for FlowShip, after Claude Desktop's relaunch-to-update control. Quiet until an update is ready, then a drawn arrow-into-tray glyph and a square ready dot. The dot is ink, never red."
    >
      <Specimen label="live: press to relaunch">
        <LiveUpdate />
      </Specimen>
      <Specimen label="ready">
        <UpdateButton state="ready" version="0.4.0" />
      </Specimen>
      <Specimen label="relaunching">
        <UpdateButton state="installing" />
      </Specimen>
      <Specimen label="failed, press to retry">
        <UpdateButton state="error" />
      </Specimen>
      <Specimen label="checking">
        <UpdateButton state="checking" />
      </Specimen>
      <Specimen label="downloading">
        <UpdateButton state="downloading" progress={0.4} />
      </Specimen>
      <Specimen label="idle: renders nothing">
        <span className="font-pixel text-px-1 text-ink-faint">
          <UpdateButton state="idle" />
          (nothing)
        </span>
      </Specimen>
    </Section>
  );
}

/* ---------------------------------------------------------------- tooltip */

function TooltipSection() {
  return (
    <Section
      id="tooltip"
      title="Tooltip"
      note="New for FlowShip, from the motion spec. Hover waits 400 ms; the next one within 800 ms shows at once; keyboard focus shows it at once. It stays while you move onto it; Escape, a press or scrolling dismisses it. It arrives in two frames, a 50 percent dither, then solid."
    >
      <Wide label="live: hover one, then slide to the next" className="w-fit">
        <span className="flex gap-2">
          <Tooltip content="Copy">
            <Button size="icon" aria-label="Copy">
              <PixelIcon name="copy" />
            </Button>
          </Tooltip>
          <Tooltip content="Search history">
            <Button size="icon" aria-label="Search">
              <PixelIcon name="search" />
            </Button>
          </Tooltip>
          <Tooltip content="Move to trash">
            <Button size="icon" variant="danger" aria-label="Delete">
              <PixelIcon name="trash" />
            </Button>
          </Tooltip>
          <Tooltip content="Settings" side="bottom">
            <Button size="icon" variant="ghost" aria-label="Settings">
              <PixelIcon name="settings" />
            </Button>
          </Tooltip>
        </span>
      </Wide>
      <Wide label="a truncated title shows its full text" className="w-48">
        <Tooltip content="Hey Ashlee, can we move the sync to 4">
          <button type="button" className="block w-full cursor-pointer truncate text-left text-[14px] leading-5 text-ink">
            Hey Ashlee, can we move the sync to 4
          </button>
        </Tooltip>
      </Wide>
      <Wide label="pinned open, above" className="w-fit">
        <div className="pt-10">
          <Tooltip content="Copy" open>
            <Button size="icon" aria-label="Copy, pinned tooltip">
              <PixelIcon name="copy" />
            </Button>
          </Tooltip>
        </div>
      </Wide>
      <Wide label="pinned open, below" className="w-fit">
        <div className="pb-10">
          <Tooltip content="Paste last transcript" side="bottom" open>
            <Button size="icon" aria-label="Paste, pinned tooltip">
              <PixelIcon name="clipboard" />
            </Button>
          </Tooltip>
        </div>
      </Wide>
      <Wide label="disabled: never shows" className="w-fit">
        <Tooltip content="Nothing" disabled>
          <Button size="icon" aria-label="No tooltip">
            <PixelIcon name="help" />
          </Button>
        </Tooltip>
      </Wide>
    </Section>
  );
}

/* ----------------------------------------------------------------- window */

function MotionToggle() {
  const [on, setOn] = useState(() => document.documentElement.getAttribute('data-motion') !== 'off');
  return (
    <Switch
      label="Motion"
      description="Off sets data-motion=off on this page; every recipe falls back to its still state, as with reduced motion."
      checked={on}
      onCheckedChange={(next) => {
        setOn(next);
        if (next) document.documentElement.removeAttribute('data-motion');
        else document.documentElement.setAttribute('data-motion', 'off');
      }}
    />
  );
}

function WindowPlayground() {
  return (
    <PixelWindowStack className="isolate h-[340px] w-full overflow-hidden">
      <FrameLayer className="[--frame-fill:var(--paper-sunken)]" />
      <PixelWindow title="scribe.log" draggable maximizable defaultPosition={{ x: 24, y: 24 }} width={300}>
        <p className="text-ink-muted">Drag me by the title bar. Double-click the title to shade me. With the title focused, the arrow keys move me 8 px, Shift 32 px.</p>
      </PixelWindow>
      <PixelWindow title="deckhand.txt" draggable defaultPosition={{ x: 220, y: 120 }} width={280}>
        <p className="text-ink-muted">Press anywhere in a window to bring it forward. The front one carries the shadow and the stripes.</p>
      </PixelWindow>
    </PixelWindowStack>
  );
}

function LaunchDemo() {
  const [open, setOpen] = useState(false);
  const [popped, setPopped] = useState(false);
  const launcher = useRef<HTMLButtonElement | null>(null);
  return (
    <div className="flex flex-col items-start gap-3">
      <span className="flex flex-wrap gap-2">
        <Button ref={launcher} onClick={() => setOpen(true)} disabled={open}>
          Open notes.txt
        </Button>
        <Button
          variant="ghost"
          onClick={() => {
            setPopped(false);
            window.setTimeout(() => setPopped(true), 50);
          }}
        >
          Pop a notice
        </Button>
      </span>
      <div className="flex min-h-[150px] w-full flex-wrap items-start gap-4">
        {open && (
          <PixelWindow role="dialog" title="notes.txt" openFrom={launcher} onClose={() => setOpen(false)} width={260}>
            <p className="text-ink-muted">You opened me, so outlines grew from the button and focus moved in. Escape closes me and focus goes back.</p>
          </PixelWindow>
        )}
        {popped && (
          <PixelWindow title="update" pop onClose={() => setPopped(false)} width={200} shadeable={false}>
            <p className="text-ink-muted">The system opened me: I dropped in and left your focus alone.</p>
          </PixelWindow>
        )}
      </div>
    </div>
  );
}

function WindowSection() {
  return (
    <Section
      id="window"
      title="Pixel window"
      note="New for FlowShip, after the retro windows on vega.io. A 24 px title bar with stripes while focused, a hard shadow on the front window, shade in four steps, optional drag with a 4 px threshold that keeps 48 px of the bar in view, and maximize that draws four outlines over the dithered veil. For the app and the site."
    >
      <Wide label="the motion switch, for checking every fallback" className="w-80">
        <MotionToggle />
      </Wide>
      <Wide label="live: two windows in a stack; scribe.log can maximize (Escape or the veil restores)">
        <WindowPlayground />
      </Wide>
      <Wide label="live: opened by you, and opened by the system" className="w-[560px]">
        <LaunchDemo />
      </Wide>
      <Wide label="focused" className="w-64">
        <PixelWindow title="deckhand.txt" focused width={240}>
          <p className="text-ink-muted">Shadow, stripes and an ink title.</p>
        </PixelWindow>
      </Wide>
      <Wide label="unfocused" className="w-64">
        <PixelWindow title="scribe.log" focused={false} width={240}>
          <p className="text-ink-muted">No shadow, no stripes, a muted title. The body is never dimmed.</p>
        </PixelWindow>
      </Wide>
      <Wide label="shaded to its title bar" className="w-64">
        <PixelWindow title="notes.txt" defaultShaded width={240}>
          <p className="text-ink-muted">Hidden while shaded.</p>
        </PixelWindow>
      </Wide>
      <Wide label="every control, as a dialog" className="w-72">
        <PixelWindow title="settings" role="dialog" maximizable onClose={() => {}} width={280}>
          <p className="text-ink-muted">Collapse, maximize and close, each named after the window for screen readers.</p>
        </PixelWindow>
      </Wide>
    </Section>
  );
}

export const EXTRA_SECTIONS: ComponentType[] = [
  SoundSection,
  ButtonSection,
  SwitchSection,
  SliderSection,
  SegmentedSection,
  InputSection,
  StepperSection,
  ProgressSection,
  PaletteSection,
  ToastSection,
  HistorySection,
  ActionLogSection,
  TerminalSection,
  ApprovalSection,
  UpdateSection,
  TooltipSection,
  WindowSection,
];
