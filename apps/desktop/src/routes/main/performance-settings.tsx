/*
 * Settings, Performance (idea 11): what FlowShip read about this computer and
 * the same three choices the setup asks. Changing the choice applies it at
 * once: the models and settings it decides move, except any you picked by
 * hand, which stay as you set them. A choice is saved alone: when it needs
 * files that are not on this computer, the section says how much and starts
 * the setup's one pass only from its Download button ("Not now" keeps the
 * choice, and each function says what is missing until then).
 */
import { useEffect, useState } from 'react';
import { bridge } from '@/bridge';
import type { DeviceChange, DevicePreference, InstallPlan } from '@/bridge/areas/device';
import { useDevice } from '@/lib/use-device';
import { InstallPassBody, useInstall } from './install-pass';
import { CHOICE_NAMES, DeviceChoice, SpecList, capabilityLine, modelStatusLine, powerHint } from '../onboarding/device-choice';
import { MarkNote, Note, Panel } from './kit';
import { SettingsPage } from './pages';
import { RunsWhere } from './runs-where';

/** What a change moved, in a sentence. */
export function changeWords(preference: DevicePreference, change: DeviceChange): string {
  const parts = [`Set to ${CHOICE_NAMES[preference]}.`];
  if (change.changed.length > 0) parts.push(`I changed ${list(change.changed)}.`);
  if (change.kept.length > 0) {
    const one = change.kept.length === 1;
    parts.push(`I left ${list(change.kept)} as ${one ? 'it is' : 'they are'}: ${one ? 'it is your choice, or it was' : 'they are your choices, or they were'} set before this choice existed.`);
  }
  const names = change.downloading.map((id) => change.info.profiles.flatMap((p) => p.missing).concat(change.info.current.missing).find((m) => m.id === id)?.name ?? id);
  if (names.length > 0) parts.push(`Downloading ${list(names)} now, in one pass. Its progress is below.`);
  return parts.join(' ');
}

function list(items: readonly string[]): string {
  if (items.length <= 1) return items[0] ?? '';
  return `${items.slice(0, -1).join(', ')} and ${items[items.length - 1]}`;
}

/** What a click on a choice does: saves it, and says what it moved and what it needs that is not here. */
export async function applyChoice(
  preference: DevicePreference,
  choose: (preference: DevicePreference, options?: { download?: boolean }) => Promise<DeviceChange>,
  plan: () => Promise<InstallPlan>,
): Promise<{ saying: string; ask: InstallPlan | null }> {
  // Saved alone: nothing downloads until the person presses the button that says how much.
  const change = await choose(preference, { download: false });
  const needs = await plan();
  return { saying: changeWords(preference, change), ask: needs.totalBytes > 0 ? needs : null };
}

export function PerformanceSection() {
  const { info, choose, refresh, problem } = useDevice();
  const [saying, setSaying] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const install = useInstall();
  // The plan of a new choice that needs files that are not here, until the person downloads them or says not now.
  const [ask, setAsk] = useState<InstallPlan | null>(null);
  const device = info?.specs.system === 'windows' ? 'this PC' : 'this Mac';

  // The power source and the free space are read when this page opens, and again when it comes back to the front.
  useEffect(() => {
    const again = () => void refresh();
    window.addEventListener('focus', again);
    return () => window.removeEventListener('focus', again);
  }, [refresh]);

  const pick = async (preference: DevicePreference) => {
    setSaving(true);
    setFailed(null);
    try {
      const { saying: said, ask: needs } = await applyChoice(preference, choose, () => bridge.device.install.plan());
      setSaying(said);
      setAsk(needs);
      void install.refresh();
    } catch {
      setFailed('I could not save that choice. Try again.');
    } finally {
      setSaving(false);
    }
  };

  const missing = install.plan?.items.filter((i) => i.status !== 'installed') ?? [];

  return (
    <SettingsPage
      section="performance"
      title="Performance"
      marker={<RunsWhere where="local" />}
      description="How this computer runs FlowShip. Every choice keeps every function. They differ in speed, battery use, memory and download size."
    >
      <Panel tone="quiet" className="flex flex-col gap-3 px-4 py-3">
        <h2 className="font-pixel text-px-1 text-ink">What I found on this computer</h2>
        {info ? (
          <>
            <SpecList specs={info.specs} />
            <p className="text-[13px] leading-5 text-ink-muted">{capabilityLine(info)}</p>
          </>
        ) : (
          <p className="text-[14px] leading-5 text-ink-muted">{problem ?? 'Reading this computer.'}</p>
        )}
      </Panel>

      <section aria-labelledby="performance-choices" className="flex flex-col gap-3">
        <h2 id="performance-choices" className="font-pixel text-px-1 text-ink">
          How do you want this computer to perform?
        </h2>
        {info ? <DeviceChoice info={info} value={info.preference ?? undefined} onChange={(p) => void pick(p)} disabled={saving} labelledBy="performance-choices" /> : null}
        {info && info.preference === null && <Note>Nothing is chosen yet. Until you choose, FlowShip runs as it always has, with Balanced as the suggestion for most computers.</Note>}
        {info && powerHint(info) && <Note icon="power">{powerHint(info)}</Note>}
        {info && modelStatusLine(info) && <Note>{modelStatusLine(info)}</Note>}
        <p aria-live="polite" className="min-h-5 text-[13px] leading-5 text-ink">
          {saying}
        </p>
        {failed && <MarkNote>{failed}</MarkNote>}
      </section>

      <section aria-labelledby="performance-downloads" className="flex flex-col gap-2">
        <h2 id="performance-downloads" className="font-pixel text-px-1 text-ink">
          {missing.length > 0 || install.status.phase === 'running' ? 'Downloads for this choice' : 'Installed for this choice'}
        </h2>
        <Panel tone="quiet" className="flex flex-col gap-2 px-4 py-3">
          {ask && install.status.phase === 'idle' ? (
            // A new choice that needs more: its plan, with Download and Not now. "Not now" keeps the choice.
            <InstallPassBody
              plan={ask}
              status={install.status}
              device={device}
              choice
              laterLabel="Not now"
              onStart={(o) => {
                setAsk(null);
                void install.start(o);
              }}
              onCancel={() => void install.cancel()}
              onContinue={() => setAsk(null)}
            />
          ) : (
            <InstallPassBody plan={install.plan} status={install.status} device={device} onStart={(o) => void install.start(o)} onCancel={() => void install.cancel()} />
          )}
        </Panel>
      </section>
    </SettingsPage>
  );
}
