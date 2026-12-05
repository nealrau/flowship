/*
 * The setup's performance question (idea 11). Owner: builder-device.
 * Contract (docs/flow-upgrade/contracts.md): the onboarding flow (builder-shell)
 * renders this step and moves on when `onDone` is called. The step shows what
 * FlowShip read about this computer, asks how the user wants it to perform with
 * three choices, and saves the answer to settings.device.preference; the app
 * then picks the models and settings for this computer and this choice.
 *
 * Every choice keeps every function. A smaller computer gets smaller models,
 * so what changes is speed, battery, memory and download size, never what
 * FlowShip can do. The words of each choice come from `device-choice.tsx`.
 *
 * The step never blocks. If the computer cannot be read (the app gives up on a
 * stuck system command after a few seconds, and this screen after twelve), the
 * person can still continue, with Balanced, which is how FlowShip ran before.
 * A click saves the choice at once, without downloading anything; "continue"
 * saves it and shows the setup's one pass (`InstallPass`): the total first, then
 * everything the choice needs in one download (the speech model for the
 * person's language, Flow's model, and the voices when the choice speaks with
 * them), so nothing downloads later except FlowShip's own updates. This pass is
 * the only place in the setup that can start a download.
 */
import { useId, useState, type ReactNode } from 'react';
import { InstallPass } from '@/routes/main/install-pass';
import type { DeviceInfo, DevicePreference } from '@/bridge/areas/device';
import { useDevice, withTimeout } from '@/lib/use-device';
import { Button } from '@ui/components/button';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { useOnboarding } from './context';
import { CHOICE_NAMES, DeviceChoice, SpecList, capabilityLine, modelStatusLine, powerHint } from './device-choice';
import { FlowSays } from './flow-says';
import { Note } from '@/routes/main/kit';
import { Card, Problem, SimulatedNote } from './kit';

export interface DeviceStepBodyProps {
  /** What was read, or null while reading and when reading failed. */
  info: DeviceInfo | null;
  /** Why nothing was read, when that is so. */
  problem: string | null;
  /** The choice shown as picked. */
  value: DevicePreference | undefined;
  saving: boolean;
  /** A problem saving, in words. */
  failed: string | null;
  onPick: (preference: DevicePreference) => void;
  onContinue: () => void;
  /** Extra notes under the choices, such as the preview's. */
  notes?: ReactNode;
}

/** The step without the voice line above it: a plain component of its props, so its states can be tested. */
export function DeviceStepBody({ info, problem, value, saving, failed, onPick, onContinue, notes }: DeviceStepBodyProps) {
  const factsId = useId();
  const choicesId = useId();
  const hint = info ? powerHint(info) : null;
  const status = info ? modelStatusLine(info) : null;
  return (
    <div className="flex flex-col gap-5">
      <Card className="flex flex-col gap-3 px-4 py-3">
        <p id={factsId} className="font-pixel text-px-1 text-ink">
          What I found on this computer
        </p>
        {info ? <SpecList specs={info.specs} /> : <p className="text-[14px] leading-5 text-ink-muted">{problem ?? 'Reading the chip, memory, cores, graphics, power and free space.'}</p>}
      </Card>

      {info ? (
        <section aria-labelledby={choicesId} className="flex flex-col gap-3">
          <p id={choicesId} className="text-[14px] leading-5 text-ink">
            <span className="font-semibold">How do you want this computer to perform?</span> Every choice keeps everything working. They differ in speed, battery use and download size.
          </p>
          <DeviceChoice info={info} value={value} onChange={onPick} disabled={saving} labelledBy={choicesId} />
          {hint && <Note>{hint}</Note>}
          {status && <Note>{status}</Note>}
        </section>
      ) : (
        <p className="text-[14px] leading-5 text-ink">I could not read this computer, so I will run as Balanced, the way I did before. You can change this later in Settings.</p>
      )}

      {failed && <Problem>{failed}</Problem>}
      {notes}

      <div>
        <Button onClick={onContinue} disabled={saving} icon={<PixelIcon name="check" />}>
          {value ? `Use ${CHOICE_NAMES[value]} and continue` : `Continue with ${CHOICE_NAMES.balanced}`}
        </Button>
      </div>
    </div>
  );
}

export function StepDevice({ onDone }: { onDone: () => void }) {
  const { info, choose, problem } = useDevice();
  const { announce } = useOnboarding();
  const [picked, setPicked] = useState<DevicePreference | undefined>();
  const [saving, setSaving] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const [fetching, setFetching] = useState(false);
  const device = info?.specs.system === 'windows' ? 'this PC' : 'this Mac';

  // What the person picked, else what they chose before, else what suits this computer. Nothing, when the computer could not be read.
  const value = picked ?? info?.preference ?? info?.recommended;

  // Saves a choice now, so any way of leaving this step keeps it. Saving never downloads: the pass below does, from its button.
  const save = async (preference: DevicePreference): Promise<boolean> => {
    setSaving(true);
    setFailed(null);
    try {
      await withTimeout(choose(preference, { download: false }), 15_000);
      return true;
    } catch {
      setFailed('I could not save that choice. You can set it later in Settings.');
      return false;
    } finally {
      setSaving(false);
    }
  };

  const pick = (preference: DevicePreference) => {
    setPicked(preference);
    void save(preference);
  };

  // Always moves on to the downloads: with the choice saved, or with Balanced, which is how FlowShip ran before the setup existed.
  const finish = async () => {
    const saved = await save(value ?? 'balanced');
    if (saved) announce(`Set to ${CHOICE_NAMES[value ?? 'balanced']}.`);
    setFetching(true);
  };

  if (fetching) {
    return (
      <div className="flex flex-col gap-5">
        <FlowSays id="device-downloads" title="What I need here." muted="One download, now. Later, only FlowShip's own updates." say={[`Everything I need to run on ${device}, in one go. You can keep using ${device} while it downloads.`]} />
        <InstallPass device={device} onContinue={onDone} laterLabel="Download later" />
        <SimulatedNote>Nothing is downloaded.</SimulatedNote>
      </div>
    );
  }

  const say = info ? [capabilityLine(info)] : [problem ? 'I could not read this computer, but everything still works.' : 'Reading this computer.'];

  return (
    <div className="flex flex-col gap-5">
      <FlowSays id="device" title="How should I run here?" muted="You can change this later in Settings." say={say} />
      <DeviceStepBody
        info={info}
        problem={problem}
        value={value}
        saving={saving}
        failed={failed}
        onPick={pick}
        onContinue={() => void finish()}
        notes={<SimulatedNote>This is a pretend computer: a MacBook Pro with 16 GB of memory.</SimulatedNote>}
      />
    </div>
  );
}
