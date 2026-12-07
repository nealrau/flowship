/*
 * Settings > Agent > Wake word (D85): say "Hey Flow" (or your own words)
 * while dictating, and what follows goes to Flow; what came before it is
 * typed as usual. Agent work runs at once, coding work opens in Code.
 *
 * Listening without a key (idea 1): the user can let Flow listen for the
 * wake word all the time. Off until they turn it on; the speech is checked
 * on this computer and anything without the wake word is dropped at once.
 * While the microphone is open the line below the switch says so, and the
 * switch turns it off in one click (the menu bar has Stop listening too).
 * Where FlowShip cannot tell that the screen is locked (no supported system
 * since Windows checks it too, part B), the switch is off and disabled, with
 * one line that says why (L13).
 */
import { useEffect, useId, useState } from 'react';
import { bridge } from '@/bridge';
import type { ListenAvailability, MicState } from '@/bridge/areas/triggers';
import { Field, Input } from '@ui/components/input';
import { Switch } from '@ui/components/switch';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { useMain } from '../context';
import { Panel } from '../kit';
import { FLOW } from './flow';

/**
 * The switch for listening without a key. Where FlowShip cannot tell that
 * the screen is locked it is off and cannot be turned on, and the line under
 * it says why (L13).
 */
export function ListenSwitch({
  on,
  ready,
  availability,
  wakeWord,
  onChange,
}: {
  on: boolean;
  ready: boolean;
  availability: ListenAvailability | null;
  wakeWord: string;
  onChange: (next: boolean) => void;
}) {
  const canListen = availability?.available ?? false;
  return (
    <>
      <Switch
        checked={on && canListen}
        disabled={!ready || !canListen}
        onCheckedChange={onChange}
        label="Listen for the wake word without a key"
        description={`The microphone stays on and ${FLOW} listens for “${wakeWord}”. What you say is checked on this computer, and anything without the wake word is dropped at once, never kept or sent.`}
      />
      {availability?.reason && <p className="text-[13px] leading-5 text-ink-muted">{availability.reason}</p>}
    </>
  );
}

/** What smart parsing does, under its switch. */
export const SMART_REQUESTS_WORDS = `Say a request without the wake word, like “open Safari”. ${FLOW} takes it when it is clearly for ${FLOW}, asks at the edge of the screen when it could be words to type, and types them if you do not answer.`;

export function WakeSettings() {
  const { settings, updateSettings } = useMain();
  const saved = settings?.wakeWord ?? `Hey ${FLOW}`;
  const on = settings?.wakeEnabled ?? true;
  const [word, setWord] = useState(saved);
  useEffect(() => setWord(saved), [saved]);
  const howId = useId();
  // Only where FlowShip can tell that the screen is locked (L13); elsewhere the switch stays off.
  const [availability, setAvailability] = useState<ListenAvailability | null>(null);
  useEffect(() => {
    let live = true;
    void bridge.triggers
      .availability()
      .then((a) => live && setAvailability(a))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, []);
  const canListen = availability?.available ?? false;
  const listen = (settings?.triggers.listen ?? false) && canListen;
  const [mic, setMic] = useState<MicState | null>(null);
  useEffect(() => {
    let live = true;
    void bridge.triggers.micState().then((m) => live && setMic(m)).catch(() => {});
    const off = bridge.on('mic', setMic);
    return () => {
      live = false;
      off();
    };
  }, [listen]);

  const save = () => {
    const next = word.trim().replace(/\s+/g, ' ');
    if (next && next !== saved) void updateSettings({ wakeWord: next });
    else setWord(saved);
  };

  const examples: { icon: 'mail' | 'mode-ghost' | 'code' | 'shield'; text: string }[] = [
    { icon: 'mail', text: `Dictate an email, then say “${saved}, send this email to all of my staff.” The email is typed, then ${FLOW} sends it.` },
    { icon: 'mode-ghost', text: `Say “in ghost mode” or “in watch mode” to choose how ${FLOW} works this time.` },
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
        <Switch
          checked={settings?.smartRequests ?? true}
          disabled={!settings}
          onCheckedChange={(next) => void updateSettings({ smartRequests: next })}
          label={`Tell requests for ${FLOW} from dictation`}
          description={SMART_REQUESTS_WORDS}
        />
        <ListenSwitch
          on={settings?.triggers.listen ?? false}
          ready={Boolean(settings)}
          availability={availability}
          wakeWord={saved}
          onChange={(next) => settings && void updateSettings({ triggers: { ...settings.triggers, listen: next } })}
        />
        {listen && (
          <p className="flex items-center gap-2 text-[13px] leading-5 text-ink" role="status">
            <PixelIcon name={mic?.listening ? 'mic-live' : 'mic-off'} className="shrink-0" />
            {mic?.listening ? `The microphone is on, listening for “${saved}”.` : mic?.dictation ? 'Paused while you dictate.' : 'Off while the screen is locked or asleep, and while you dictate.'}
          </p>
        )}
        {listen && (
          <>
            <Switch
              checked={settings?.triggers.confirmHeard ?? false}
              disabled={!settings}
              onCheckedChange={(next) => settings && void updateSettings({ triggers: { ...settings.triggers, confirmHeard: next } })}
              label={`Ask before running what ${FLOW} heard`}
              description={`${FLOW} then asks in the approval queue at the edge of the screen, and no window comes forward. Otherwise ${FLOW} shows what it heard and waits a few seconds, so you can stop it with Esc or Stop. Esc and Stop keep working while it plans and while it runs.`}
            />
            <p className="text-[13px] leading-5 text-ink-muted">
              Anyone you can hear near this computer, a video included, can ask {FLOW} too. What {FLOW} hears never runs in Rogue mode or with more than Auto mode allows, in any step, and never takes its mode from the words. {FLOW} takes one heard request at a time and drops a second one that comes meanwhile. A coding task it hears is asked about in the approval queue first. After your Allow it waits in Code for you to start.
            </p>
          </>
        )}
        <Field label="Wake word" hint={`Two short words work best, like “Hey ${FLOW}”. It has to start a sentence.`}>
          <Input
            value={word}
            disabled={!on && !listen}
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
