/*
 * Step 1, Hello: Flow introduces itself, asks once what to call you, and
 * makes the local promise.
 */
import { useEffect, useId, useRef, useState } from 'react';
import { Input } from '@ui/components/input';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { useOnboarding } from './context';
import { FlowSays } from './flow-says';
import { Card } from './kit';
import { APP, deviceWord, FLOW } from './steps';

/** The name used in greetings (displayName). Saved on Enter, on leaving the field, and on leaving the step. */
function NameField() {
  const { settings, updateSettings } = useOnboarding();
  const saved = settings?.displayName ?? '';
  // null until the person types, so the field follows the saved name as it loads.
  const [draft, setDraft] = useState<string | null>(null);
  const inputId = useId();
  const latest = useRef({ draft, saved, updateSettings });
  latest.current = { draft, saved, updateSettings };

  const save = () => {
    const { draft: typed, saved: before, updateSettings: update } = latest.current;
    if (typed === null) return;
    const next = typed.trim();
    if (next !== before) void update({ displayName: next });
  };

  // Leaving the step saves what was typed.
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useEffect(() => () => save(), []);

  return (
    <form
      className="flex flex-col gap-2 pt-2"
      onSubmit={(event) => {
        event.preventDefault();
        save();
      }}
    >
      <label htmlFor={inputId} className="font-pixel text-px-1 text-ink">
        What should I call you?
      </label>
      <Input
        id={inputId}
        value={draft ?? saved}
        onChange={(event) => setDraft(event.target.value)}
        onBlur={save}
        disabled={!settings}
        placeholder="Your first name"
        autoComplete="given-name"
        spellCheck={false}
        wrapperClassName="max-w-72"
      />
    </form>
  );
}

export function HelloStep() {
  const { platform, native } = useOnboarding();
  const device = deviceWord(platform);

  // Agent plans with Apple's on-device model, so on Windows only dictation is promised offline.
  const local = platform === 'windows' ? 'Dictation works here, even with networking off.' : 'Dictation and Agent work here, even with networking off.';
  const promises = [
    { icon: 'chip' as const, title: `Runs on ${device}`, text: local },
    {
      icon: 'wifi' as const,
      title: 'Online only when it has to be',
      text: 'Only model downloads, update checks, and Code mode touch the network. Code talks to the provider you choose.',
    },
    { icon: 'eye-off' as const, title: 'No telemetry', text: `${APP} never reports what you say or do.` },
  ];

  return (
    <div className="flex flex-col gap-6">
      <FlowSays id="hello" large title={`Hi, I'm ${FLOW}.`} muted="Let's get you set up." say={['You talk, I type, right where your cursor is.']}>
        <NameField />
      </FlowSays>
      <Card as="section" className="p-5" lg>
        <h2 className="sr-only">The promise</h2>
        <ul className="flex flex-col gap-4">
          {promises.map((p) => (
            <li key={p.icon} className="flex items-start gap-3">
              <PixelIcon name={p.icon} className="mt-[2px] shrink-0 text-ink" />
              <span className="flex min-w-0 flex-col gap-1">
                <span className="font-pixel text-px-1 text-ink">{p.title}</span>
                <span className="text-[14px] leading-5 text-ink-muted">{p.text}</span>
              </span>
            </li>
          ))}
        </ul>
      </Card>
      {!native && (
        <p className="flex items-start gap-2 text-[13px] leading-5 text-ink-muted">
          <PixelIcon name="info" className="mt-[2px] shrink-0 text-ink" />
          <span>
            <span className="font-semibold text-ink">This is the browser preview.</span> Permissions, the microphone, models, Agent, and Code are simulated, so
            nothing here touches your computer.
          </span>
        </p>
      )}
    </div>
  );
}
