/*
 * Settings > Flow > Emergency stop (src-tauri emergency.rs): the switch, the
 * key and how many taps, a place to try it that stops nothing, and what it
 * stops. The dictation key cannot be the emergency key: choosing it says so
 * and changes nothing.
 */
import { useEffect, useState } from 'react';
import { bridge } from '@/bridge';
import { EMERGENCY_KEYS, emergencyDefaults, emergencyFor, keyWords, leastPresses, takenBy, type EmergencyKey, type EmergencyPress, type EmergencySettings, type EmergencyState } from '@/bridge/areas/emergency';
import { Button } from '@ui/components/button';
import { cn } from '@ui/components/cn';
import { Select } from '@ui/components/input';
import { FrameLayer } from '@ui/components/pixel';
import { SegmentedControl } from '@ui/components/segmented-control';
import { Switch } from '@ui/components/switch';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { useMain } from '../context';
import { key as cap } from '../format';
import { Keys, MarkNote, Note, Panel, Rule, SettingRow } from '../kit';
import { SettingsPageBody } from '../pages';
import { pageTitleId } from '../routes';
import { FLOW } from './flow';

const capital = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);
const TIMES: Record<number, string> = { 2: 'twice', 3: 'three times', 4: 'four times' };

/** "Tap right Command three times, quickly." */
export const howTo = (s: EmergencySettings) => `Tap ${keyWords(s.key)} ${TIMES[s.presses] ?? `${s.presses} times`}, quickly.`;
export const WHAT_IT_STOPS = `It stops ${FLOW}'s tasks, anything another agent does through ${FLOW}, Code, a lesson, a dictation and ${FLOW}'s voice, lets go of the microphone, and answers no to anything that waits for your OK. Other apps and downloads go on.`;

export function EmergencyPage() {
  const { settings, updateSettings } = useMain();
  const saved = emergencyFor(settings?.emergency ?? emergencyDefaults, settings?.pushKey);
  const taken = takenBy(settings?.pushKey);
  const [refused, setRefused] = useState<EmergencyKey | null>(null);
  const [state, setState] = useState<EmergencyState | null>(null);
  // Accessibility can be turned on while the page is open: the permissions event says when to look again.
  useEffect(() => {
    let live = true;
    const read = () => void bridge.emergency.state().then((s) => live && setState(s)).catch(() => undefined);
    read();
    const off = bridge.on('permissions', read);
    return () => {
      live = false;
      off();
    };
  }, []);
  const set = (patch: Partial<EmergencySettings>) => void updateSettings({ emergency: emergencyFor({ ...saved, ...patch }, settings?.pushKey) });

  return (
    <SettingsPageBody titleId={pageTitleId('emergency')} title="Emergency stop">
      <Panel tone="quiet" className="px-4 py-1">
        <div className="py-3">
          <Switch
            checked={saved.on}
            disabled={!settings}
            onCheckedChange={(on) => set({ on })}
            label="Stop everything from the keyboard"
            description={`${howTo(saved)} It works in every app, even when ${FLOW} is stuck. Shortcuts such as Command-C never set it off.`}
            data-setting="emergency-on"
          />
        </div>
        {state && !state.listening && state.reason && (
          <div className="flex flex-wrap items-center gap-3 pb-3">
            <MarkNote className="min-w-0 flex-1">{state.reason}</MarkNote>
            {state.needsAccessibility && (
              <Button size="sm" variant="primary" onClick={() => void bridge.system.openSettingsPane('accessibility')}>
                Open Settings
              </Button>
            )}
          </div>
        )}
        <Rule />
        <SettingRow label="Key" footer={refused ? <MarkNote>{`${capital(keyWords(refused))} is your dictation key. Choose another key for the emergency stop.`}</MarkNote> : undefined}>
          {(ids) => (
            <Select<EmergencyKey>
              id={ids.controlId}
              aria-labelledby={ids.labelId}
              options={EMERGENCY_KEYS.map((k) => ({ value: k.value, label: capital(k.words), hint: k.value === taken ? 'dictation key' : undefined }))}
              value={saved.key}
              disabled={!settings || !saved.on}
              onValueChange={(key) => {
                setRefused(key === taken ? key : null);
                if (key !== taken) set({ key });
              }}
              className="w-60"
            />
          )}
        </SettingRow>
        <Rule />
        <SettingRow label="Taps" labelAs="span" description={saved.key === 'escape' ? `Esc takes at least three: pressing it twice already stops a task.` : undefined}>
          {(ids) => (
            <SegmentedControl<string>
              aria-labelledby={ids.labelId}
              options={[2, 3, 4].map((n) => ({ value: String(n), label: String(n), disabled: !settings || !saved.on || n < leastPresses(saved.key) }))}
              value={String(saved.presses)}
              onValueChange={(n) => set({ presses: Number(n) })}
            />
          )}
        </SettingRow>
      </Panel>
      <TryIt settings={saved} ready={Boolean(settings) && saved.on && (state?.listening ?? false)} />
      <Note icon="stop">{WHAT_IT_STOPS}</Note>
      <Note>The menu bar menu has Stop everything too, and it works without the keyboard.</Note>
    </SettingsPageBody>
  );
}

/** The practice area: each clean tap fills a box, and the last one says it was recognized. Nothing stops. */
export function TryIt({ settings, ready }: { settings: EmergencySettings; ready: boolean }) {
  const [on, setOn] = useState(false);
  const [press, setPress] = useState<EmergencyPress | null>(null);
  const open = on && ready;
  useEffect(() => {
    if (!open) return;
    setPress(null);
    let clear = 0;
    const off = bridge.on('emergency-press', (p) => {
      setPress(p);
      window.clearTimeout(clear);
      // A count that went nowhere empties again; the last tap's word stays a little longer.
      clear = window.setTimeout(() => setPress(null), p.done ? 3000 : 1200);
    });
    const renew = () => void bridge.emergency.practice(true).catch(() => undefined);
    renew();
    const every = window.setInterval(renew, 5000);
    return () => {
      off();
      window.clearTimeout(clear);
      window.clearInterval(every);
      void bridge.emergency.practice(false).catch(() => undefined);
    };
  }, [open, settings.key, settings.presses]);
  const count = press?.count ?? 0;
  return (
    <Panel tone="quiet" className="flex flex-col gap-3 px-4 py-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex min-w-0 flex-col gap-1.5">
          <span className="font-pixel text-px-1 text-ink">Try it</span>
          <span className="text-[13px] leading-5 text-ink-muted">{open ? `${howTo(settings)} Nothing stops while you practice.` : 'Practice the taps here without stopping anything.'}</span>
        </div>
        <Button size="sm" variant={open ? 'secondary' : 'primary'} disabled={!ready} onClick={() => setOn(!open)}>
          {open ? 'Done' : 'Practice'}
        </Button>
      </div>
      {open && (
        <div className="flex flex-wrap items-center gap-4" data-practice={press?.done ? 'done' : count}>
          <Keys keys={[cap(settings.key === 'escape' ? 'esc' : settings.key)]} />
          <span aria-hidden className="flex items-center gap-2">
            {Array.from({ length: settings.presses }, (_, i) => (
              <span key={i} className="relative isolate grid size-6 place-items-center">
                <FrameLayer className={cn(i < count ? '[--frame-fill:var(--ink)]' : '[--frame-fill:var(--paper-sunken)]')} />
              </span>
            ))}
          </span>
          <span role="status" className="flex items-center gap-2 text-[13px] leading-5 text-ink">
            {press?.done ? (
              <>
                <PixelIcon name="check" className="shrink-0" />
                Recognized. This would have stopped everything.
              </>
            ) : count > 0 ? (
              `${count} of ${settings.presses}`
            ) : (
              'Waiting for the first tap.'
            )}
          </span>
        </div>
      )}
    </Panel>
  );
}
