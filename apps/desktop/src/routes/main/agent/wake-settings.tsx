/*
 * Settings > Agent > Wake word (D85): say "Hey Flow" (or your own words)
 * while dictating, and what follows goes to Flow; what came before it is
 * typed as usual. Agent work runs at once, coding work opens in Code.
 */
import { useEffect, useId, useState } from 'react';
import { Field, Input } from '@ui/components/input';
import { Switch } from '@ui/components/switch';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { useMain } from '../context';
import { Panel } from '../kit';
import { FLOW } from './flow';

export function WakeSettings() {
  const { settings, updateSettings } = useMain();
  const saved = settings?.wakeWord ?? `Hey ${FLOW}`;
  const on = settings?.wakeEnabled ?? true;
  const [word, setWord] = useState(saved);
  useEffect(() => setWord(saved), [saved]);
  const howId = useId();

  const save = () => {
    const next = word.trim().replace(/\s+/g, ' ');
    if (next && next !== saved) void updateSettings({ wakeWord: next });
    else setWord(saved);
  };

  const examples: { icon: 'mail' | 'mode-ninja' | 'code' | 'shield'; text: string }[] = [
    { icon: 'mail', text: `Dictate an email, then say “${saved}, send this email to all of my staff.” The email is typed, then ${FLOW} sends it.` },
    { icon: 'mode-ninja', text: `Say “in ninja mode” or “in watch mode” to choose how ${FLOW} works this time.` },
    { icon: 'code', text: `Coding work, like “${saved}, fix the failing test in the Flowship repo,” goes to Code.` },
    { icon: 'shield', text: `Every step follows your permission mode, so ${FLOW} still asks where it would ask anyway.` },
  ];

  return (
    <div className="flex flex-col gap-5">
      <Panel tone="quiet" className="flex flex-col gap-4 px-4 py-4">
        <Switch
          checked={on}
          onCheckedChange={(next) => void updateSettings({ wakeEnabled: next })}
          label="Listen for the wake word while you dictate"
          description={`What you say after it goes to ${FLOW}. What you said before it is typed as usual.`}
        />
        <Field label="Wake word" hint={`Two short words work best, like “Hey ${FLOW}”. It has to start a sentence.`}>
          <Input
            value={word}
            disabled={!on}
            maxLength={40}
            autoComplete="off"
            spellCheck={false}
            onChange={(event) => setWord(event.target.value)}
            onBlur={save}
            onKeyDown={(event) => {
              if (event.key === 'Enter') {
                event.preventDefault();
                save();
              }
              if (event.key === 'Escape') setWord(saved);
            }}
            wrapperClassName="w-64"
          />
        </Field>
      </Panel>
      <section aria-labelledby={howId} className="flex flex-col gap-3">
        <h2 id={howId} className="font-display text-disp-1 text-ink">
          How it works
        </h2>
        <ul className="flex flex-col gap-2.5">
          {examples.map((e) => (
            <li key={e.icon} className="flex items-start gap-3 text-[14px] leading-6 text-ink-muted">
              <PixelIcon name={e.icon} className="mt-[4px] shrink-0 text-ink" />
              <span>{e.text}</span>
            </li>
          ))}
        </ul>
      </section>
    </div>
  );
}
